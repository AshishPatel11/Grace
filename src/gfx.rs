//! Drawing with Direct2D + DirectWrite.
//!
//! DirectWrite is the same text engine Windows Terminal uses: it handles font
//! fallback (emoji, symbols, Hindi) and joins letters correctly for us.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::Vector2;

use crate::layout::Rect;
use crate::win::wstr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(m(self.0, o.0), m(self.1, o.1), m(self.2, o.2))
    }
    pub fn f(self, a: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0 as f32 / 255.0, g: self.1 as f32 / 255.0, b: self.2 as f32 / 255.0, a }
    }
    /// 0x00BBGGRR for DWM.
    pub fn bgr(self) -> u32 {
        (self.2 as u32) << 16 | (self.1 as u32) << 8 | self.0 as u32
    }
}

pub fn d2r(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

pub struct Gfx {
    pub dw: IDWriteFactory,
    d2d: ID2D1Factory,
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    /// Top-to-bottom colour blends, one per pair of colours.
    grads: RefCell<HashMap<(u32, u32), ID2D1LinearGradientBrush>>,
    /// Lights that fade out from their middle, one per colour.
    glows: RefCell<HashMap<u32, ID2D1RadialGradientBrush>>,
    /// App icons drawn once into small pictures (see `app_icon`).
    tiles: RefCell<HashMap<(IconLook, String, u32), ID2D1Bitmap>>,
    /// A small tile of noise (see `grain`).
    noise: RefCell<Option<ID2D1BitmapBrush>>,
    /// Shapes made once per size (kind, size in quarter pixels), around the point 0,0.
    shapes: RefCell<HashMap<(u8, u32), ID2D1PathGeometry>>,
    /// The last picture of `sheet`, and its key.
    sheet: RefCell<Option<(String, ID2D1Bitmap)>>,
    /// Round ends for the lines of small icons.
    round_ends: Option<ID2D1StrokeStyle>,
    /// What `shift` set.
    shifted: Cell<f32>,
    /// See `see_through`.
    solid: Cell<f32>,
    coll: IDWriteFontCollection,
    /// 0 regular, 1 bold, 2 italic, 3 bold italic.
    pub fmts: Vec<IDWriteTextFormat>,
    pub ui: IDWriteTextFormat,
    pub ui_bold: IDWriteTextFormat,
    pub ui_small: IDWriteTextFormat,
    pub ui_center: IDWriteTextFormat,
    pub ui_small_center: IDWriteTextFormat,
    /// The second line under a name, and other quiet words.
    pub ui_sub: IDWriteTextFormat,
    pub ui_sub_center: IDWriteTextFormat,
    pub ui_sub_bold: IDWriteTextFormat,
    /// The heading of a panel.
    pub ui_title: IDWriteTextFormat,
    /// One line in the terminal's letters, for a question box. Zoom does not change it.
    pub code_line: IDWriteTextFormat,
    /// Headings in Claude's chat: [# Title, ## Title].
    pub heads: Vec<IDWriteTextFormat>,
    /// The page of a sleeping tab: [title, smaller title, text, how to wake it, a key, a folder].
    pub page: Vec<IDWriteTextFormat>,
    /// The typing box: terminal font, wraps long lines.
    pub boxf: IDWriteTextFormat,
    /// Windows' icon font (Segoe Fluent Icons, or Segoe MDL2 Assets on Windows 10), centred.
    pub icons: IDWriteTextFormat,
    /// The same at text size, for icons inside a line of small text.
    /// For buttons with small words (the bar under a tab).
    pub icons_mid: IDWriteTextFormat,
    pub icons_small: IDWriteTextFormat,
    pub icons_big: IDWriteTextFormat,
    face: IDWriteFontFace,
    pub cell_w: f32,
    pub cell_h: f32,
    pub baseline: f32,
    pub underline_y: f32,
    pub line_th: f32,
    pub scale: f32,
    pub font_pt: f32,
    pub family: String,
    coverage: RefCell<HashMap<char, bool>>,
    /// Shaped text pieces, shared by all panes (two generations, ~4000 pieces max).
    /// How wide a text is, for each font (by its address). Asked many times in every frame.
    widths: RefCell<HashMap<usize, HashMap<String, f32>>>,
    /// Texts of `text_kept`, ready to draw, for each font and size of the box.
    kept: RefCell<HashMap<(usize, u32, u32), HashMap<String, IDWriteTextLayout>>>,
    /// Texts of `block` and how many lines they have, for each font, width and most lines.
    blocks: RefCell<HashMap<(usize, u32, usize, String), (IDWriteTextLayout, usize)>>,
    seg_cache: RefCell<(HashMap<(Vec<u16>, u8), IDWriteTextLayout>, HashMap<(Vec<u16>, u8), IDWriteTextLayout>)>,
    /// Symbols and emoji drawn once into small pictures (colour glyphs are slow to draw every frame).
    bmp_cache: RefCell<(HashMap<BmpKey, Pic>, HashMap<BmpKey, Pic>)>,
    /// Picture previews as GPU bitmaps: key -> (bitmap, original width, height). None = could not load.
    pics: RefCell<HashMap<String, Option<(ID2D1Bitmap, u32, u32)>>>,
    wic: RefCell<Option<windows::Win32::Graphics::Imaging::IWICImagingFactory>>,
}

/// Where a preview picture comes from.
#[derive(Clone)]
pub enum PicSource {
    Bytes(Vec<u8>),
    File(String),
}

/// The colours of an app icon: top and bottom of the plate, and the letter.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconLook {
    pub plate: (Rgb, Rgb),
    pub letter: Rgb,
}

/// A picture decoded into plain pixels (blue, green, red, see-through; 4 bytes each).
pub struct Pixels {
    /// The picture's own size.
    pub size: (u32, u32),
    /// The size of `bits`: smaller for a big picture.
    pub w: u32,
    pub h: u32,
    pub bits: Vec<u8>,
    /// Some of it is see-through.
    pub clear: bool,
}

/// Picture files bigger than this are not shown.
const MAX_PICTURE_FILE: u64 = 100 << 20;

/// Decodes a picture on any thread (slow for big ones). Shrunk to at most `max` on its long side.
pub fn pixels(src: &PicSource, max: u32) -> Option<Pixels> {
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        pixels_by(&wic, src, max)
    }
}

/// The result needs neither the file nor the bytes any more: other programs can write and delete
/// the file while the picture is on screen.
fn pixels_by(wic: &windows::Win32::Graphics::Imaging::IWICImagingFactory, src: &PicSource, max: u32) -> Option<Pixels> {
    let read;
    let bytes = match src {
        PicSource::Bytes(b) => b,
        PicSource::File(p) => {
            read = read_at_most(p, MAX_PICTURE_FILE)?;
            &read
        }
    };
    unsafe {
        let (conv, ow, oh) = open_picture(wic, bytes, max)?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        let mut bits = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut bits).ok()?;
        let clear = bits.chunks_exact(4).any(|p| p[3] < 255);
        Some(Pixels { size: (ow, oh), w, h, bits, clear })
    }
}

/// A whole file, or None when it has more than `max` bytes.
fn read_at_most(path: &str, max: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= max).then_some(b)
}

/// A picture as Direct2D likes it, and its own size. `bytes` must live as long as the result, and
/// as long as a Direct2D bitmap made straight from it (that one keeps it): they are read late.
unsafe fn open_picture(
    wic: &windows::Win32::Graphics::Imaging::IWICImagingFactory,
    bytes: &[u8],
    max: u32,
) -> Option<(windows::Win32::Graphics::Imaging::IWICFormatConverter, u32, u32)> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Imaging::*;
    let s = wic.CreateStream().ok()?;
    s.InitializeFromMemory(bytes).ok()?;
    let dec = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
    let frame = dec.GetFrame(0).ok()?;
    let (mut w, mut h) = (0u32, 0u32);
    frame.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (max as f32 / w.max(h) as f32).min(1.0);
    let source: IWICBitmapSource = if scale < 1.0 {
        let sw = ((w as f32 * scale).round() as u32).max(1);
        let sh = ((h as f32 * scale).round() as u32).max(1);
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant).ok()?;
        sc.cast().ok()?
    } else {
        frame.cast().ok()?
    };
    let conv = wic.CreateFormatConverter().ok()?;
    conv.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None::<&IWICPalette>, 0.0, WICBitmapPaletteTypeMedianCut)
        .ok()?;
    Some((conv, w, h))
}

type BmpKey = (Vec<u16>, u8, u32);
type Pic = (ID2D1Bitmap, f32, f32);

impl Gfx {
    pub fn new(family: &str, font_pt: f32, scale: f32) -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut coll: Option<IDWriteFontCollection> = None;
            dw.GetSystemFontCollection(&mut coll, false)?;
            let coll = coll.unwrap();
            let dummy = dw.CreateTextFormat(
                w!("Segoe UI"),
                &coll,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0,
                w!("en-us"),
            )?;
            let face = Self::find_face(&coll, family)?;
            let ends = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() };
            let round_ends = d2d.CreateStrokeStyle(&ends, None).ok();
            let mut g = Gfx {
                dw,
                d2d,
                rt: None,
                brush: None,
                grads: Default::default(),
                glows: Default::default(),
                tiles: Default::default(),
                noise: Default::default(),
                shapes: Default::default(),
                sheet: Default::default(),
                round_ends,
                shifted: Cell::new(0.0),
                solid: Cell::new(1.0),
                coll,
                fmts: vec![dummy.clone(), dummy.clone(), dummy.clone(), dummy.clone()],
                ui: dummy.clone(),
                ui_bold: dummy.clone(),
                ui_small: dummy.clone(),
                ui_center: dummy.clone(),
                ui_small_center: dummy.clone(),
                ui_sub: dummy.clone(),
                ui_sub_center: dummy.clone(),
                ui_sub_bold: dummy.clone(),
                ui_title: dummy.clone(),
                code_line: dummy.clone(),
                heads: vec![dummy.clone(), dummy.clone()],
                page: Vec::new(),
                boxf: dummy.clone(),
                icons: dummy.clone(),
                icons_mid: dummy.clone(),
                icons_small: dummy.clone(),
                icons_big: dummy,
                face,
                cell_w: 8.0,
                cell_h: 16.0,
                baseline: 12.0,
                underline_y: 14.0,
                line_th: 1.0,
                scale,
                font_pt,
                family: family.to_string(),
                coverage: RefCell::new(HashMap::new()),
                widths: Default::default(),
                kept: Default::default(),
                blocks: Default::default(),
                seg_cache: RefCell::new(Default::default()),
                bmp_cache: RefCell::new(Default::default()),
                pics: RefCell::new(HashMap::new()),
                wic: RefCell::new(None),
            };
            g.rebuild_fonts()?;
            Ok(g)
        }
    }

    fn find_face(coll: &IDWriteFontCollection, family: &str) -> Result<IDWriteFontFace> {
        unsafe {
            for name in [family, "Cascadia Mono", "Consolas"] {
                let mut idx = 0u32;
                let mut exists = windows::core::BOOL(0);
                coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists)?;
                if exists.as_bool() {
                    let fam = coll.GetFontFamily(idx)?;
                    let font = fam.GetFirstMatchingFont(
                        DWRITE_FONT_WEIGHT_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        DWRITE_FONT_STYLE_NORMAL,
                    )?;
                    return font.CreateFontFace();
                }
            }
            Err(windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))
        }
    }

    pub fn set_font(&mut self, family: &str, pt: f32, scale: f32) -> Result<()> {
        if family != self.family {
            self.face = Self::find_face(&self.coll, family)?;
            self.family = family.to_string();
            self.coverage.borrow_mut().clear();
        }
        self.font_pt = pt;
        self.scale = scale;
        self.rebuild_fonts()
    }

    fn rebuild_fonts(&mut self) -> Result<()> {
        // New fonts can get the addresses of the old ones.
        self.widths.borrow_mut().clear();
        self.kept.borrow_mut().clear();
        self.blocks.borrow_mut().clear();
        *self.seg_cache.borrow_mut() = Default::default();
        *self.bmp_cache.borrow_mut() = Default::default();
        unsafe {
            let px = self.font_pt * 96.0 / 72.0 * self.scale;
            let mut m = DWRITE_FONT_METRICS::default();
            self.face.GetMetrics(&mut m);
            let upem = m.designUnitsPerEm as f32;
            let cp = ['0' as u32];
            let mut gi = [0u16];
            self.face.GetGlyphIndices(cp.as_ptr(), 1, gi.as_mut_ptr())?;
            let mut gm = [DWRITE_GLYPH_METRICS::default()];
            self.face.GetDesignGlyphMetrics(gi.as_ptr(), 1, gm.as_mut_ptr(), false)?;
            let asc = m.ascent as f32 * px / upem;
            let desc = m.descent as f32 * px / upem;
            let gap = (m.lineGap as f32 * px / upem).max(0.0);
            self.cell_w = gm[0].advanceWidth as f32 * px / upem;
            self.cell_h = (asc + desc + gap).ceil();
            self.baseline = (asc + (self.cell_h - asc - desc) / 2.0).round();
            self.underline_y = self.baseline - m.underlinePosition as f32 * px / upem;
            self.line_th = (m.underlineThickness as f32 * px / upem).round().max(1.0);

            let fam = HSTRING::from(self.family.as_str());
            let mut fmts = Vec::new();
            for (weight, style) in [
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL),
                (DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL),
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC),
                (DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_ITALIC),
            ] {
                let f = self.dw.CreateTextFormat(&fam, &self.coll, weight, style, DWRITE_FONT_STRETCH_NORMAL, px, w!("en-us"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, self.cell_h, self.baseline)?;
                fmts.push(f);
            }
            self.fmts = fmts;
            let bf = self.dw.CreateTextFormat(&fam, &self.coll, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px, w!("en-us"))?;
            bf.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            bf.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, self.cell_h, self.baseline)?;
            self.boxf = bf;

            let ui_px = 13.0 * self.scale;
            self.ui = self.ui_format(ui_px, DWRITE_FONT_WEIGHT_NORMAL, false)?;
            self.ui_bold = self.ui_format(ui_px, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?;
            self.ui_small = self.ui_format(10.5 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?;
            self.ui_center = self.ui_format(ui_px, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.ui_small_center = self.ui_format(10.5 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?;
            self.ui_sub = self.ui_format(11.5 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, false)?;
            self.ui_sub_center = self.ui_format(11.5 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.ui_sub_bold = self.ui_format(11.5 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?;
            let big = if self.has_family("Segoe UI Variable Display") { "Segoe UI Variable Display" } else { "Segoe UI" };
            self.ui_title = self.ui_format_in(big, 16.0 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?;
            self.code_line = self.ui_format_in(&self.family, 12.0 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, false)?;
            let icon_font = if self.has_family("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            self.icons = self.ui_format_in(icon_font, 14.0 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.icons_mid = self.ui_format_in(icon_font, 13.0 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.icons_small = self.ui_format_in(icon_font, 10.0 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.icons_big = self.ui_format_in(icon_font, 16.0 * self.scale, DWRITE_FONT_WEIGHT_NORMAL, true)?;
            self.heads = vec![
                self.ui_format(px * 1.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
                self.ui_format(px * 1.22, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            ];
            let words = if self.has_family("Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" };
            let tiny = if self.has_family("Segoe UI Variable Small") { "Segoe UI Variable Small" } else { "Segoe UI" };
            self.page = vec![
                self.lines_format(big, 28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 36.0)?,
                self.lines_format(big, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 26.0)?,
                self.lines_format(words, 14.0, DWRITE_FONT_WEIGHT_NORMAL, 22.0)?,
                self.ui_format_in(words, 14.0 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
                self.ui_format_in(tiny, 12.0 * self.scale, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?,
                self.lines_format(&self.family, 13.0, DWRITE_FONT_WEIGHT_NORMAL, 22.0)?,
            ];
            Ok(())
        }
    }

    pub fn has_family(&self, name: &str) -> bool {
        let mut idx = 0u32;
        let mut exists = windows::core::BOOL(0);
        unsafe { self.coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists) }.is_ok() && exists.as_bool()
    }

    fn ui_format(&self, px: f32, weight: DWRITE_FONT_WEIGHT, center: bool) -> Result<IDWriteTextFormat> {
        // Made for screens, with a cut for small sizes. Windows 10 only has the older one.
        let cut = if px < 12.0 * self.scale { "Segoe UI Variable Small" } else { "Segoe UI Variable Text" };
        self.ui_format_in(if self.has_family(cut) { cut } else { "Segoe UI" }, px, weight, center)
    }

    fn ui_format_in(&self, family: &str, px: f32, weight: DWRITE_FONT_WEIGHT, center: bool) -> Result<IDWriteTextFormat> {
        unsafe {
            let f = self.dw.CreateTextFormat(
                &HSTRING::from(family),
                &self.coll,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px,
                w!("en-us"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            if center {
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            f.SetTrimming(&trim, &sign)?;
            Ok(f)
        }
    }

    /// For `block`: words in the middle, over lines that are `line` high (both at 100%).
    fn lines_format(&self, family: &str, px: f32, weight: DWRITE_FONT_WEIGHT, line: f32) -> Result<IDWriteTextFormat> {
        let f = self.ui_format_in(family, px * self.scale, weight, true)?;
        unsafe {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            // The letters of Segoe UI stand around a point 0.414 of their size over the baseline.
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line * self.scale, (line / 2.0 + 0.414 * px) * self.scale)?;
        }
        Ok(f)
    }

    /// Does the main font have this character? If not, DirectWrite falls back
    /// to another font with a different width, so we place it cell by cell.
    pub fn has_glyph(&self, c: char) -> bool {
        if c.is_ascii() {
            return true;
        }
        if let Some(v) = self.coverage.borrow().get(&c) {
            return *v;
        }
        let cp = [c as u32];
        let mut gi = [0u16];
        let ok = unsafe { self.face.GetGlyphIndices(cp.as_ptr(), 1, gi.as_mut_ptr()).is_ok() } && gi[0] != 0;
        self.coverage.borrow_mut().insert(c, ok);
        ok
    }

    // ---------- render target ----------

    pub fn ensure_target(&mut self, hwnd: HWND) -> Result<()> {
        if self.rt.is_some() {
            return Ok(());
        }
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: rc.right.max(1) as u32, height: rc.bottom.max(1) as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hprops)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            let brush = rt.CreateSolidColorBrush(&Rgb(255, 255, 255).f(1.0), None)?;
            self.rt = Some(rt);
            self.brush = Some(brush);
        }
        Ok(())
    }

    /// The size of the picture that is drawn. Another size than the window: Windows stretches it.
    pub fn target_size(&self) -> Option<(u32, u32)> {
        self.rt.as_ref().map(|rt| unsafe { rt.GetPixelSize() }).map(|s| (s.width, s.height))
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Some(rt) = &self.rt {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U { width: w.max(1), height: h.max(1) });
            }
        }
    }

    pub fn drop_target(&mut self) {
        *self.bmp_cache.borrow_mut() = Default::default();
        self.pics.borrow_mut().clear();
        self.rt = None;
        self.brush = None;
        self.grads.borrow_mut().clear();
        self.glows.borrow_mut().clear();
        self.tiles.borrow_mut().clear();
        *self.sheet.borrow_mut() = None;
        *self.noise.borrow_mut() = None;
    }

    pub fn begin(&self, clear: Rgb) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.BeginDraw();
                rt.Clear(Some(&clear.f(1.0)));
            }
        }
    }

    /// Returns false when the GPU target was lost and must be made again.
    pub fn end(&self) -> bool {
        match &self.rt {
            Some(rt) => match unsafe { rt.EndDraw(None, None) } {
                Ok(()) => true,
                Err(e) => {
                    crate::log(&format!("EndDraw failed: {e:?}"));
                    false
                }
            },
            None => true,
        }
    }

    fn brush(&self, c: Rgb, a: f32) -> &ID2D1SolidColorBrush {
        let b = self.brush.as_ref().unwrap();
        unsafe { b.SetColor(&c.f(a * self.solid.get())) };
        b
    }

    pub fn fill(&self, r: Rect, c: Rgb) {
        self.fill_a(r, c, 1.0)
    }

    pub fn fill_a(&self, r: Rect, c: Rgb, a: f32) {
        if let Some(rt) = &self.rt {
            unsafe { rt.FillRectangle(&d2r(r), self.brush(c, a)) };
        }
    }

    pub fn round(&self, r: Rect, radius: f32, c: Rgb, a: f32) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let rr = D2D1_ROUNDED_RECT { rect: d2r(r), radiusX: radius, radiusY: radius };
                rt.FillRoundedRectangle(&rr, self.brush(c, a));
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
        }
    }

    pub fn outline(&self, r: Rect, radius: f32, c: Rgb, width: f32) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let rr = D2D1_ROUNDED_RECT { rect: d2r(r.inset(width / 2.0)), radiusX: radius, radiusY: radius };
                rt.DrawRoundedRectangle(&rr, self.brush(c, 1.0), width, None);
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, c: Rgb) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
                rt.FillEllipse(&e, self.brush(c, 1.0));
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgb) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                rt.DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, self.brush(c, 1.0), width, None);
                rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
        }
    }

    /// A rounded box corner: a line from `a` to `b`, a quarter circle to `c`, a line to `d`.
    pub fn corner(&self, pts: [(f32, f32); 4], radius: f32, clockwise: bool, width: f32, col: Rgb) {
        let (Some(rt), Ok(geo)) = (&self.rt, unsafe { self.d2d.CreatePathGeometry() }) else { return };
        unsafe {
            let Ok(sink) = geo.Open() else { return };
            let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
            sink.BeginFigure(v(pts[0]), windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(v(pts[1]));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: v(pts[2]),
                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(v(pts[3]));
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
            if sink.Close().is_err() {
                return;
            }
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.DrawGeometry(&geo, self.brush(col, 1.0), width, None);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    /// Text you type in the letters of buttons and menus.
    pub fn wrapped_ui(&self, s: &[u16], width: f32) -> Option<IDWriteTextLayout> {
        unsafe {
            let l = self.dw.CreateTextLayout(s, &self.ui, width.max(10.0), 100_000.0).ok()?;
            let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = l.SetTrimming(&DWRITE_TRIMMING::default(), None);
            Some(l)
        }
    }

    /// Text for the typing box, wrapped to `width` (not cached: it changes on every key).
    pub fn wrapped(&self, s: &[u16], width: f32) -> Option<IDWriteTextLayout> {
        unsafe { self.dw.CreateTextLayout(s, &self.boxf, width.max(10.0), 100_000.0).ok() }
    }

    /// Windows' own icon in the middle of `r`, in the size for buttons with small words.
    pub fn icon(&self, glyph: &str, r: Rect, c: Rgb) {
        use windows::Win32::Graphics::Direct2D::{D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE};
        let Some(rt) = &self.rt else { return };
        let w = 18.0 * self.scale;
        // The smoothing for words gives thin lines blue and brown edges.
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        self.text(glyph, &self.icons_mid, Rect::new((r.cx() - w / 2.0).round(), (r.cy() - w / 2.0).round(), w, w), c);
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE) };
    }

    /// The same around (cx, cy), `px` high.
    pub fn icon_at(&self, glyph: &str, cx: f32, cy: f32, px: f32, c: Rgb) {
        let Some(rt) = &self.rt else { return };
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        self.text_grow(glyph, &self.icons_big, cx - px, cy, 2.0 * px, px / (16.0 * self.scale), c, 1.0);
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE) };
    }

    /// What git tools draw for a change: a box with a plus and a minus.
    pub fn icon_diff(&self, r: Rect, c: Rgb, plus: Rgb, minus: Rgb) {
        let s = self.scale;
        let (cx, cy, h) = (r.cx().round(), r.cy().round(), (6.0 * s).round());
        let th = (1.1 * s).round().max(1.0);
        self.outline(Rect::new(cx - h, cy - h, 2.0 * h, 2.0 * h), 2.5 * s, c, 1.0 * s);
        let arm = (2.0 * s).round();
        let (px, py, my) = (cx - th / 2.0, cy - (1.0 * s).round() - th / 2.0, cy + (3.0 * s).round());
        self.fill(Rect::new(px - arm, py, 2.0 * arm + th, th), plus);
        self.fill(Rect::new(px, py - arm, th, 2.0 * arm + th), plus);
        self.fill(Rect::new(px - arm, my, 2.0 * arm + th, th), minus);
    }

    /// And for a commit: a dot on a line.
    pub fn icon_commit(&self, r: Rect, c: Rgb) {
        let s = self.scale;
        let (cx, cy, rad, w) = (r.cx(), r.cy().round() + 0.5, 2.9 * s, 1.2 * s);
        self.ring(cx, cy, rad, w, c, 1.0);
        self.stroke(&[(cx - 6.2 * s, cy), (cx - rad, cy)], w, c, 1.0);
        self.stroke(&[(cx + rad, cy), (cx + 6.2 * s, cy)], w, c, 1.0);
    }

    fn wic(&self) -> Option<windows::Win32::Graphics::Imaging::IWICImagingFactory> {
        use windows::Win32::Graphics::Imaging::{IWICImagingFactory, CLSID_WICImagingFactory};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
        if let Some(f) = self.wic.borrow().as_ref() {
            return Some(f.clone());
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            *self.wic.borrow_mut() = Some(f.clone());
            Some(f)
        }
    }

    /// A picture for a preview, made once and kept. `load` is only called the first time.
    /// The picture is shrunk to at most `max` pixels on its long side (saves GPU memory).
    pub fn picture(&self, key: &str, max: u32, load: impl FnOnce() -> Option<PicSource>) -> Option<(ID2D1Bitmap, u32, u32)> {
        if let Some(v) = self.pics.borrow().get(key) {
            return v.clone();
        }
        let made = load().and_then(|src| self.decode(src, max));
        // Only keep successes: a chat picture that is not in the log yet may appear a moment later.
        if made.is_some() {
            let mut m = self.pics.borrow_mut();
            if m.len() > 64 {
                m.clear();
            }
            m.insert(key.to_string(), made.clone());
        }
        made
    }

    fn decode(&self, src: PicSource, max: u32) -> Option<(ID2D1Bitmap, u32, u32)> {
        // Not CreateBitmapFromWicBitmap: such a bitmap keeps the file open as long as it lives.
        let p = pixels_by(&self.wic()?, &src, max)?;
        Some((self.bitmap(p.w, p.h, &p.bits)?, p.size.0, p.size.1))
    }

    fn bitmap(&self, w: u32, h: u32, bits: &[u8]) -> Option<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        if w == 0 || h == 0 || bits.len() < w as usize * h as usize * 4 {
            return None;
        }
        unsafe { self.rt.as_ref()?.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bits.as_ptr() as *const _), w * 4, &props).ok() }
    }

    /// Keeps a picture another thread decoded, for `picture(key, ..)`; the one `key` had goes.
    pub fn put_picture(&self, key: &str, p: &Pixels) -> bool {
        let made = self.bitmap(p.w, p.h, &p.bits).map(|b| (b, p.size.0, p.size.1));
        let ok = made.is_some();
        let mut m = self.pics.borrow_mut();
        if m.len() > 64 {
            m.clear();
        }
        m.insert(key.to_string(), made);
        ok
    }

    /// Forgets the pictures `keep` says no to.
    pub fn keep_pictures(&self, keep: impl Fn(&str) -> bool) {
        self.pics.borrow_mut().retain(|k, _| keep(k));
    }

    /// A chessboard of two colours, for under a see-through picture.
    pub fn checker(&self, r: Rect, cell: f32, a: Rgb, b: Rgb) {
        let px = |c: Rgb| [c.2, c.1, c.0, 255];
        // Two by two pixels, drawn big and over and over.
        let Some((rt, tile)) = self.rt.as_ref().zip(self.bitmap(2, 2, &[px(a), px(b), px(b), px(a)].concat())) else { return };
        let look = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        };
        let at = windows_numerics::Matrix3x2 { M11: cell, M12: 0.0, M21: 0.0, M22: cell, M31: r.x, M32: r.y };
        unsafe {
            if let Ok(brush) = rt.CreateBitmapBrush(&tile, Some(&look), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: at })) {
                rt.FillRectangle(&d2r(r), &brush);
            }
        }
    }

    /// Draw a picture stretched into `r` (smooth scaling).
    pub fn draw_picture(&self, b: &ID2D1Bitmap, r: Rect) {
        if let Some(rt) = &self.rt {
            unsafe { rt.DrawBitmap(b, Some(&d2r(r)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        }
    }

    /// Draw a picture so it fills `r` edge to edge: the middle part is kept, the
    /// sides (or top and bottom) that do not fit are cut off.
    pub fn draw_picture_cover(&self, b: &ID2D1Bitmap, r: Rect) {
        let Some(rt) = &self.rt else { return };
        let s = unsafe { b.GetSize() };
        if s.width <= 0.0 || s.height <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let want = r.w / r.h;
        let (sw, sh) = if s.width / s.height > want { (s.height * want, s.height) } else { (s.width, s.width / want) };
        let src = D2D_RECT_F { left: (s.width - sw) / 2.0, top: (s.height - sh) / 2.0, right: (s.width + sw) / 2.0, bottom: (s.height + sh) / 2.0 };
        unsafe { rt.DrawBitmap(b, Some(&d2r(r)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src)) };
    }

    pub fn clip(&self, r: Rect) {
        if let Some(rt) = &self.rt {
            unsafe { rt.PushAxisAlignedClip(&d2r(r), D2D1_ANTIALIAS_MODE_ALIASED) };
        }
    }

    /// The brush that blends from `top` to `bottom` (colour, opacity), made once per pair.
    fn grad(&self, top: (Rgb, f32), bottom: (Rgb, f32)) -> Option<ID2D1LinearGradientBrush> {
        let rt = self.rt.as_ref()?;
        let key = |(c, o): (Rgb, f32)| u32::from_be_bytes([c.0, c.1, c.2, (o * 255.0) as u8]);
        use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
        match self.grads.borrow_mut().entry((key(top), key(bottom))) {
            std::collections::hash_map::Entry::Occupied(e) => Some(e.get().clone()),
            std::collections::hash_map::Entry::Vacant(e) => {
                let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: top.0.f(top.1) }, D2D1_GRADIENT_STOP { position: 1.0, color: bottom.0.f(bottom.1) }];
                let made = unsafe {
                    rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                        .and_then(|s| rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default(), None, &s))
                };
                Some(e.insert(made.ok()?).clone())
            }
        }
    }

    fn fill_round(&self, r: Rect, radius: f32, b: &ID2D1Brush) {
        let Some(rt) = &self.rt else { return };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: d2r(r), radiusX: radius, radiusY: radius }, b);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    /// A rounded box whose colour blends from `top` to `bottom` (each with its opacity);
    /// `a` fades the whole box.
    pub fn blend(&self, r: Rect, radius: f32, top: (Rgb, f32), bottom: (Rgb, f32), a: f32) {
        self.blend_to(r, radius, top, bottom, a, (r.x, r.bottom()));
    }

    /// Like `blend`, from left to right.
    pub fn blend_side(&self, r: Rect, left: (Rgb, f32), right: (Rgb, f32), a: f32) {
        self.blend_to(r, 0.0, left, right, a, (r.right(), r.y));
    }

    fn blend_to(&self, r: Rect, radius: f32, top: (Rgb, f32), bottom: (Rgb, f32), a: f32, end: (f32, f32)) {
        let Some(b) = self.grad(top, bottom) else { return };
        unsafe {
            b.SetStartPoint(Vector2 { X: r.x, Y: r.y });
            b.SetEndPoint(Vector2 { X: end.0, Y: end.1 });
            b.SetOpacity(a);
        }
        self.fill_round(r, radius, &b.into());
    }

    /// The light comes a little from the left: the blend runs down and slightly to the right.
    fn aim(b: &ID2D1LinearGradientBrush, r: Rect, a: f32) {
        let (dx, dy) = (0.17, 0.985);
        let k = (r.w * dx + r.h * dy) / 2.0;
        unsafe {
            b.SetStartPoint(Vector2 { X: r.cx() - dx * k, Y: r.cy() - dy * k });
            b.SetEndPoint(Vector2 { X: r.cx() + dx * k, Y: r.cy() + dy * k });
            b.SetOpacity(a);
        }
    }

    /// The thin edge of a glass plate: white, brighter where the light comes from
    /// (`top` and `bottom` are its opacities).
    pub fn lit_edge(&self, r: Rect, radius: f32, top: f32, bottom: f32, width: f32, a: f32) {
        let white = Rgb::hex(0xFFFFFF);
        self.blend_edge(r, radius, (white, top), (white, bottom), width, a);
    }

    /// The same in any two colours, each with its opacity.
    pub fn blend_edge(&self, r: Rect, radius: f32, top: (Rgb, f32), bottom: (Rgb, f32), width: f32, a: f32) {
        let (Some(rt), Some(b)) = (&self.rt, self.grad(top, bottom)) else { return };
        Self::aim(&b, r, a * self.solid.get());
        let rr = D2D1_ROUNDED_RECT { rect: d2r(r.inset(width / 2.0)), radiusX: radius - width / 2.0, radiusY: radius - width / 2.0 };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.DrawRoundedRectangle(&rr, &b, width, None);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    /// Light of colour `c` on the rounded box `r`: strongest (`a`) at `at`, gone `reach`
    /// (x, y) further out.
    pub fn glow(&self, r: Rect, radius: f32, at: (f32, f32), reach: (f32, f32), c: Rgb, a: f32) {
        let Some(rt) = &self.rt else { return };
        use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
        let b = match self.glows.borrow_mut().entry(u32::from_be_bytes([0, c.0, c.1, c.2])) {
            std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
            std::collections::hash_map::Entry::Vacant(e) => {
                // Softer than a straight line: no visible rim where it ends.
                let stops = [(0.0, 1.0), (0.25, 0.80), (0.5, 0.45), (0.75, 0.14), (1.0, 0.0)].map(|(position, o)| D2D1_GRADIENT_STOP { position, color: c.f(o) });
                let made = unsafe {
                    rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                        .and_then(|s| rt.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES::default(), None, &s))
                };
                let Ok(b) = made else { return };
                e.insert(b).clone()
            }
        };
        unsafe {
            b.SetCenter(Vector2 { X: at.0, Y: at.1 });
            b.SetRadiusX(reach.0);
            b.SetRadiusY(reach.1);
            b.SetOpacity(a * self.solid.get());
        }
        self.fill_round(r, radius, &b.into());
    }

    /// Noise much too faint to see. A dark blend has few steps, so on a big screen it shows
    /// rings; the noise breaks up their edges.
    pub fn grain(&self, r: Rect, radius: f32) {
        use windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED;
        let Some(rt) = &self.rt else { return };
        let mut noise = self.noise.borrow_mut();
        if noise.is_none() {
            const N: u32 = 128;
            let mut x = 0x2545_F491u32;
            let bits: Vec<u8> = (0..N * N)
                .flat_map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    // White or black, 0 to 3 of 255.
                    let a = (x >> 8 & 3) as u8;
                    let c = if x >> 16 & 1 == 1 { a } else { 0 };
                    [c, c, c, a]
                })
                .collect();
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let again = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
            *noise = unsafe {
                rt.CreateBitmap(D2D_SIZE_U { width: N, height: N }, Some(bits.as_ptr() as *const _), N * 4, &props)
                    .and_then(|b| rt.CreateBitmapBrush(&b, Some(&again), None))
                    .ok()
            };
        }
        if let Some(b) = noise.as_ref() {
            self.fill_round(r, radius, b.into());
        }
    }

    /// A soft shadow under the rounded box `r`, `drop` lower, that fades out over `blur`.
    pub fn shadow(&self, r: Rect, radius: f32, drop: f32, blur: f32, a: f32) {
        // More steps for a wider one, so that you never see them.
        let n = ((blur / self.scale / 3.0) as usize).clamp(3, 8);
        for k in 0..n {
            let grow = blur * (0.5 - k as f32 / (n - 1) as f32);
            let o = r.inset(-grow);
            self.round(Rect::new(o.x, o.y + drop, o.w, o.h), (radius + grow).max(2.0), Rgb::hex(0), a / n as f32);
        }
    }

    /// A shape from `shapes`, made by `draw` the first time.
    fn shape_of(&self, kind: u8, size: f32, draw: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
        match self.shapes.borrow_mut().entry((kind, (size * 4.0).round() as u32)) {
            std::collections::hash_map::Entry::Occupied(e) => Some(e.get().clone()),
            std::collections::hash_map::Entry::Vacant(e) => unsafe {
                let geo = self.d2d.CreatePathGeometry().ok()?;
                let sink = geo.Open().ok()?;
                draw(&sink);
                sink.Close().ok()?;
                Some(e.insert(geo).clone())
            },
        }
    }

    /// Runs `f` with the point 0,0 moved to (x, y).
    fn moved(&self, x: f32, y: f32, f: impl FnOnce(&ID2D1HwndRenderTarget)) {
        let Some(rt) = &self.rt else { return };
        unsafe {
            rt.SetTransform(&windows_numerics::Matrix3x2::translation(self.shifted.get() + x, y));
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            f(rt);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            rt.SetTransform(&windows_numerics::Matrix3x2::translation(self.shifted.get(), 0.0));
        }
    }

    /// An app icon with a letter: a plate whose sides bend into its corners without a
    /// visible start, lit from above, with a short shadow. `r` is square. It is drawn once
    /// with `size` pixels, then copied (and stretched to `r`): the shape has many points.
    pub fn app_icon(&self, letter: &str, look: IconLook, fmt: &IDWriteTextFormat, size: f32, r: Rect, a: f32) {
        let Some(rt) = &self.rt else { return };
        let size = size.round().max(1.0);
        // Room for the shadow around it.
        let pad = (6.0 * self.scale).ceil();
        let key = (look, letter.to_string(), size as u32);
        if !self.tiles.borrow().contains_key(&key) {
            let mut tiles = self.tiles.borrow_mut();
            if tiles.len() > 200 {
                tiles.clear();
            }
            let Ok(pic) = self.draw_icon(rt, letter, look, fmt, size, pad) else { return };
            tiles.insert(key.clone(), pic);
        }
        let tiles = self.tiles.borrow();
        unsafe { rt.DrawBitmap(&tiles[&key], Some(&d2r(r.inset(-pad * r.w / size))), a * self.solid.get(), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }

    fn draw_icon(&self, rt: &ID2D1HwndRenderTarget, letter: &str, look: IconLook, fmt: &IDWriteTextFormat, size: f32, pad: f32) -> Result<ID2D1Bitmap> {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D_SIZE_F};
        let s = self.scale;
        let white = Rgb::hex(0xFFFFFF);
        let black = Rgb::hex(0);
        let full = size + 2.0 * pad;
        let shape = |half: f32| -> Result<ID2D1PathGeometry> {
            // |x|^5 + |y|^5 = 1, as straight pieces much shorter than you can see.
            let at = |k: usize| {
                let (sin, cos) = (k as f32 / 160.0 * std::f32::consts::TAU).sin_cos();
                let p = |v: f32| v.signum() * v.abs().powf(2.0 / 5.0) * half;
                Vector2 { X: p(cos), Y: p(sin) }
            };
            unsafe {
                let geo = self.d2d.CreatePathGeometry()?;
                let sink = geo.Open()?;
                sink.BeginFigure(at(0), D2D1_FIGURE_BEGIN_FILLED);
                (1..160).for_each(|k| sink.AddLine(at(k)));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                Ok(geo)
            }
        };
        let half = size / 2.0;
        let plate = shape(half)?;
        let line = (0.9 * s).max(1.0);
        let rim = shape(half - line / 2.0)?;
        unsafe {
            let size_f = D2D_SIZE_F { width: full, height: full };
            let size_u = D2D_SIZE_U { width: full as u32, height: full as u32 };
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let c = rt.CreateCompatibleRenderTarget(Some(&size_f), Some(&size_u), Some(&format), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
            c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let solid = c.CreateSolidColorBrush(&white.f(1.0), None)?;
            let blend = |top: D2D1_COLOR_F, bottom: D2D1_COLOR_F| -> Result<ID2D1LinearGradientBrush> {
                let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: top }, D2D1_GRADIENT_STOP { position: 1.0, color: bottom }];
                let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: -half }, endPoint: Vector2 { X: 0.0, Y: half } };
                c.CreateLinearGradientBrush(&line, None, &c.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?)
            };
            c.BeginDraw();
            c.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let down = |y: f32| c.SetTransform(&windows_numerics::Matrix3x2::translation(full / 2.0, full / 2.0 + y));
            for (y, o) in [(0.8, 0.20), (1.8, 0.14), (3.0, 0.08), (4.2, 0.04)] {
                down(y * s);
                solid.SetColor(&black.f(o));
                c.FillGeometry(&plate, &solid, None);
            }
            down(0.0);
            c.FillGeometry(&plate, &blend(look.plate.0.f(1.0), look.plate.1.f(1.0))?, None);
            c.DrawGeometry(&rim, &blend(white.f(0.34), white.f(0.03))?, line, None);
            c.SetTransform(&windows_numerics::Matrix3x2::identity());
            let ws = wstr(letter);
            let l = self.dw.CreateTextLayout(&ws, fmt, full, full)?;
            l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            // Capitals sit a little low in their line: up to the middle of the plate.
            let y = -0.02 * size;
            solid.SetColor(&black.f(0.22));
            c.DrawTextLayout(Vector2 { X: 0.0, Y: y + 0.9 * s }, &l, &solid, D2D1_DRAW_TEXT_OPTIONS_NONE);
            solid.SetColor(&look.letter.f(1.0));
            c.DrawTextLayout(Vector2 { X: 0.0, Y: y }, &l, &solid, D2D1_DRAW_TEXT_OPTIONS_NONE);
            c.EndDraw(None, None)?;
            c.GetBitmap()
        }
    }

    /// A quarter of a ring, from the top to the right.
    pub fn quarter(&self, cx: f32, cy: f32, radius: f32, width: f32, c: Rgb, a: f32) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_SIZE_F};
        let geo = self.shape_of(1, radius, |sink| unsafe {
            sink.BeginFigure(Vector2 { X: 0.0, Y: -radius }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: radius, Y: 0.0 },
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        let Some(geo) = geo else { return };
        self.moved(cx, cy, |rt| unsafe { rt.DrawGeometry(&geo, self.brush(c, a), width, self.round_ends.as_ref()) });
    }

    /// A part of a ring (`part` = 0 to 1), from the top to the right and around.
    pub fn arc(&self, cx: f32, cy: f32, radius: f32, width: f32, part: f32, c: Rgb, a: f32) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_SIZE_F};
        let step = (part.clamp(0.0, 1.0) * 100.0).round() as u8;
        match step {
            0 => return,
            100 => return self.ring(cx, cy, radius, width, c, a),
            _ => {}
        }
        // A shape for each percent, kept like the others.
        let geo = self.shape_of(100 + step, radius, |sink| unsafe {
            let turn = step as f32 / 100.0 * std::f32::consts::TAU;
            sink.BeginFigure(Vector2 { X: 0.0, Y: -radius }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: radius * turn.sin(), Y: -radius * turn.cos() },
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if step > 50 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        let Some(geo) = geo else { return };
        self.moved(cx, cy, |rt| unsafe { rt.DrawGeometry(&geo, self.brush(c, a), width, self.round_ends.as_ref()) });
    }

    /// One light of the logo's ring: it comes out of the dark ring behind it and gets brighter up
    /// to its round head. `at`: where the head is, as a part of a whole turn from the top.
    pub fn comet(&self, cx: f32, cy: f32, radius: f32, width: f32, at: f32, dark: Rgb, head: Rgb) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_SIZE_F};
        // A blend is straight and cannot follow a ring, so this is four short pieces.
        const PIECES: usize = 4;
        const LEN: f32 = 42.0 / 360.0 * std::f32::consts::TAU;
        let on = |turn: f32| Vector2 { X: radius * turn.sin(), Y: -radius * turn.cos() };
        let geo = self.shape_of(2, radius, |sink| unsafe {
            sink.BeginFigure(on(0.0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                // A little longer: no gap to the next one, which goes over it.
                point: on(LEN + 0.02),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        let Some(geo) = geo else { return };
        let end = at * std::f32::consts::TAU;
        let ink = |k: usize| (dark.mix(head, (k as f32 / PIECES as f32).powf(1.46)), 1.0);
        self.moved(cx, cy, |rt| unsafe {
            for k in 0..PIECES {
                let Some(b) = self.grad(ink(k), ink(k + 1)) else { return };
                b.SetStartPoint(on(0.0));
                b.SetEndPoint(on(LEN));
                b.SetOpacity(self.solid.get());
                let (sin, cos) = (end - (PIECES - k) as f32 * LEN).sin_cos();
                rt.SetTransform(&windows_numerics::Matrix3x2 { M11: cos, M12: sin, M21: -sin, M22: cos, M31: self.shifted.get() + cx, M32: cy });
                rt.DrawGeometry(&geo, &b, width, None);
            }
        });
        let p = on(end);
        self.disc(cx + p.X, cy + p.Y, width / 2.0, head, 1.0);
    }

    /// Lines from point to point with round ends and corners.
    pub fn stroke(&self, pts: &[(f32, f32)], width: f32, c: Rgb, a: f32) {
        let Some(rt) = &self.rt else { return };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            for p in pts.windows(2) {
                rt.DrawLine(Vector2 { X: p[0].0, Y: p[0].1 }, Vector2 { X: p[1].0, Y: p[1].1 }, self.brush(c, a), width, self.round_ends.as_ref());
            }
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn disc(&self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        self.round(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), r, c, a);
    }

    /// A ring; `r` is the middle of its line.
    pub fn ring(&self, cx: f32, cy: f32, r: f32, width: f32, c: Rgb, a: f32) {
        let Some(rt) = &self.rt else { return };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, self.brush(c, a), width, None);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    /// From here on all is drawn see-through (1 = solid again), each part by itself. For big things:
    /// after a `begin_layer` of a whole pane, Direct2D keeps 6 MB for good.
    pub fn see_through(&self, a: f32) {
        self.solid.set(a);
    }

    /// Everything until `end_fade` is drawn see-through (`a` = 1: solid), as one picture.
    pub fn begin_layer(&self, r: Rect, a: f32) {
        use std::mem::ManuallyDrop;
        let Some(rt) = &self.rt else { return };
        let p = D2D1_LAYER_PARAMETERS {
            contentBounds: d2r(r),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: a,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_INITIALIZE_FOR_CLEARTYPE,
        };
        unsafe { rt.PushLayer(&p, None) };
    }

    /// A picture that is drawn only once, at `at` (whole pixels), `w` x `h` big: `draw` gets an
    /// empty sheet the first time a `key` is asked for. Only the last sheet is kept.
    pub fn sheet(&self, key: &str, at: (f32, f32), w: f32, h: f32, draw: impl FnOnce(&ID2D1RenderTarget) -> Result<()>) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D_SIZE_F};
        let Some(rt) = &self.rt else { return };
        let mut kept = self.sheet.borrow_mut();
        if kept.as_ref().is_none_or(|(k, _)| k != key) {
            let made = unsafe {
                let (size, pixels) = (D2D_SIZE_F { width: w, height: h }, D2D_SIZE_U { width: w as u32, height: h as u32 });
                let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
                rt.CreateCompatibleRenderTarget(Some(&size), Some(&pixels), Some(&format), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).and_then(|c| {
                    c.BeginDraw();
                    c.Clear(Some(&Rgb::hex(0).f(0.0)));
                    let drawn = draw(&c);
                    c.EndDraw(None, None)?;
                    drawn?;
                    c.GetBitmap()
                })
            };
            let Ok(pic) = made else { return };
            *kept = Some((key.to_string(), pic));
        }
        let Some((_, pic)) = kept.as_ref() else { return };
        let r = Rect::new(at.0, at.1, w, h);
        unsafe { rt.DrawBitmap(pic, Some(&d2r(r)), self.solid.get(), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }

    /// What is drawn until `end_fade` gets fainter towards the top and the bottom of `r`,
    /// over these heights (0 = a plain cut), whatever is behind it.
    pub fn begin_fade(&self, r: Rect, top: f32, bottom: f32) {
        use std::mem::ManuallyDrop;
        use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
        let Some(rt) = &self.rt else { return };
        let stop = |y: f32, o: f32| D2D1_GRADIENT_STOP { position: y / r.h.max(1.0), color: Rgb::hex(0).f(o) };
        let gone = |h: f32| if h > 0.0 { 0.0 } else { 1.0 };
        let stops = [stop(0.0, gone(top)), stop(top, 1.0), stop(r.h - bottom, 1.0), stop(r.h, gone(bottom))];
        unsafe {
            let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: r.y }, endPoint: Vector2 { X: 0.0, Y: r.bottom() } };
            let mask = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|s| rt.CreateLinearGradientBrush(&line, None, &s));
            let mut p = D2D1_LAYER_PARAMETERS {
                contentBounds: d2r(r),
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
                maskTransform: windows_numerics::Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(mask.ok().map(|b| b.into())),
                layerOptions: D2D1_LAYER_OPTIONS_INITIALIZE_FOR_CLEARTYPE,
            };
            rt.PushLayer(&p, None);
            ManuallyDrop::drop(&mut p.opacityBrush);
        }
    }

    /// Everything drawn until `end_fade` is see-through as a whole (`a` = 1 is solid).
    pub fn begin_ghost(&self, r: Rect, a: f32) {
        use std::mem::ManuallyDrop;
        let Some(rt) = &self.rt else { return };
        let p = D2D1_LAYER_PARAMETERS {
            contentBounds: d2r(r),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: a,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { rt.PushLayer(&p, None) };
    }

    pub fn end_fade(&self) {
        if let Some(rt) = &self.rt {
            unsafe { rt.PopLayer() };
        }
    }

    /// A card that floats over the rest: a soft shadow below it, the card, a thin edge.
    pub fn float(&self, r: Rect, radius: f32, fill: Rgb, edge: Rgb) {
        let s = self.scale;
        for (grow, drop, a) in [(14.0, 8.0, 0.10), (8.0, 5.0, 0.14), (3.0, 2.0, 0.22)] {
            let o = r.inset(-grow * s);
            self.round(Rect::new(o.x, o.y + drop * s, o.w, o.h), radius + grow * s, Rgb::hex(0), a);
        }
        self.round(r, radius, fill, 1.0);
        self.outline(r, radius, edge, 1.0);
    }

    /// Makes what is already drawn in `r` look like a card with round corners: paints the
    /// four corners outside the curve in the colour around it, then a thin edge.
    pub fn card_edge(&self, r: Rect, radius: f32, around: Rgb, edge: Rgb) {
        use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_SIZE_F};
        let (Some(rt), Ok(geo)) = (&self.rt, unsafe { self.d2d.CreatePathGeometry() }) else { return };
        unsafe {
            let Ok(sink) = geo.Open() else { return };
            for (cx, cy, dx, dy) in [(r.x, r.y, 1.0, 1.0), (r.right(), r.y, -1.0, 1.0), (r.right(), r.bottom(), -1.0, -1.0), (r.x, r.bottom(), 1.0, -1.0)] {
                sink.BeginFigure(Vector2 { X: cx, Y: cy }, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(Vector2 { X: cx + dx * radius, Y: cy });
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 { X: cx, Y: cy + dy * radius },
                    size: D2D_SIZE_F { width: radius, height: radius },
                    rotationAngle: 0.0,
                    sweepDirection: if dx * dy > 0.0 { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            if sink.Close().is_err() {
                return;
            }
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.FillGeometry(&geo, self.brush(around, 1.0), None);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        self.outline(r, radius, edge, 1.0);
    }

    /// Draws everything after this `dx` pixels further right (0 = normal again).
    pub fn shift(&self, dx: f32) {
        self.shifted.set(dx);
        if let Some(rt) = &self.rt {
            unsafe { rt.SetTransform(&windows_numerics::Matrix3x2::translation(dx, 0.0)) };
        }
    }

    pub fn unclip(&self) {
        if let Some(rt) = &self.rt {
            unsafe { rt.PopAxisAlignedClip() };
        }
    }

    /// Draw UI text inside a rect (vertically centred, cut with "…" if too long).
    pub fn text(&self, s: &str, fmt: &IDWriteTextFormat, r: Rect, c: Rgb) {
        self.text_a(s, fmt, r, c, 1.0);
    }

    /// The same, see-through: for words on a background of several colours.
    pub fn text_a(&self, s: &str, fmt: &IDWriteTextFormat, r: Rect, c: Rgb, a: f32) {
        if let Some(rt) = &self.rt {
            let ws = wstr(s);
            unsafe {
                rt.DrawText(
                    &ws,
                    fmt,
                    &d2r(r),
                    self.brush(c, a),
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                )
            };
        }
    }

    /// The same as `text_a`, for words that stay for many frames: they are laid out only once.
    pub fn text_kept(&self, s: &str, fmt: &IDWriteTextFormat, r: Rect, c: Rgb, a: f32) {
        let Some(rt) = &self.rt else { return };
        let key = (windows::core::Interface::as_raw(fmt) as usize, r.w.to_bits(), r.h.to_bits());
        let mut kept = self.kept.borrow_mut();
        if kept.len() > 200 {
            // Something moved or got another size many times.
            kept.clear();
        }
        let box_ = kept.entry(key).or_default();
        if !box_.contains_key(s) {
            if box_.len() > 100 {
                box_.clear();
            }
            let Ok(l) = (unsafe { self.dw.CreateTextLayout(&wstr(s), fmt, r.w.max(0.0), r.h.max(0.0)) }) else { return };
            box_.insert(s.to_string(), l);
        }
        let how = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP;
        unsafe { rt.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &box_[s], self.brush(c, a), how) };
    }

    /// Words over at most `max` lines, `w` wide; what does not fit is cut with "…", and `end` always
    /// stays. Laid out once and kept. Returns how many lines it has too.
    pub fn block(&self, s: &str, end: &str, fmt: &IDWriteTextFormat, w: f32, max: usize) -> Option<(IDWriteTextLayout, usize)> {
        let key = (windows::core::Interface::as_raw(fmt) as usize, w.to_bits(), max, format!("{s}{end}"));
        if let Some(b) = self.blocks.borrow().get(&key) {
            return Some(b.clone());
        }
        let lay = |t: &str| {
            let l = unsafe { self.dw.CreateTextLayout(&wstr(t), fmt, w.max(1.0), 10_000.0) }.ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { l.GetMetrics(&mut m) }.ok()?;
            Some((l, m.lineCount as usize))
        };
        let mut made = lay(&key.3)?;
        if made.1 > max {
            let letters: Vec<char> = s.chars().collect();
            let cut = |n: usize| lay(&format!("{}…{end}", letters[..n].iter().collect::<String>().trim_end()));
            let (mut fits, mut too_long) = (0, letters.len());
            while too_long - fits > 1 {
                let n = (fits + too_long) / 2;
                if cut(n)?.1 <= max { fits = n } else { too_long = n }
            }
            made = cut(fits)?;
        }
        let mut all = self.blocks.borrow_mut();
        if all.len() >= 40 {
            all.clear();
        }
        all.insert(key, made.clone());
        Some(made)
    }

    /// One line of text drawn `k` times its size (while something grows). It starts at `x`
    /// and its middle is at `cy`; `w` is the room it has.
    pub fn text_grow(&self, s: &str, fmt: &IDWriteTextFormat, x: f32, cy: f32, w: f32, k: f32, c: Rgb, a: f32) {
        let Some(rt) = &self.rt else { return };
        let dx = self.shifted.get();
        let m = windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x * (1.0 - k) + dx, M32: cy * (1.0 - k) };
        let h = 40.0 * self.scale;
        unsafe { rt.SetTransform(&m) };
        self.text_a(s, fmt, Rect::new(x, cy - h / 2.0, w / k, h), c, a);
        unsafe { rt.SetTransform(&windows_numerics::Matrix3x2::translation(dx, 0.0)) };
    }

    pub fn measure(&self, s: &str, fmt: &IDWriteTextFormat) -> f32 {
        let font = windows::core::Interface::as_raw(fmt) as usize;
        if let Some(w) = self.widths.borrow().get(&font).and_then(|m| m.get(s)) {
            return *w;
        }
        let w = self.measure_new(s, fmt);
        // Long texts are rarely asked twice. The rest are a few hundred: names, labels, numbers.
        if s.len() <= 80 {
            let mut all = self.widths.borrow_mut();
            let m = all.entry(font).or_default();
            if m.len() >= 1000 {
                m.clear();
            }
            m.insert(s.to_string(), w);
        }
        w
    }

    fn measure_new(&self, s: &str, fmt: &IDWriteTextFormat) -> f32 {
        unsafe {
            let ws = wstr(s);
            match self.dw.CreateTextLayout(&ws, fmt, 10_000.0, 100.0) {
                Ok(l) => {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = l.GetMetrics(&mut m);
                    m.widthIncludingTrailingWhitespace
                }
                Err(_) => 0.0,
            }
        }
    }

    pub fn make_layout(&self, s: &[u16], fmt: usize, underline: bool, strike: bool) -> Option<IDWriteTextLayout> {
        let key = (s.to_vec(), fmt as u8 | (underline as u8) << 2 | (strike as u8) << 3);
        {
            let mut c = self.seg_cache.borrow_mut();
            if let Some(l) = c.0.get(&key) {
                return Some(l.clone());
            }
            if let Some(l) = c.1.remove(&key) {
                c.0.insert(key, l.clone());
                return Some(l);
            }
        }
        let l = self.shape(s, fmt, underline, strike)?;
        let mut c = self.seg_cache.borrow_mut();
        if c.0.len() > 4000 {
            c.1 = std::mem::take(&mut c.0);
        }
        c.0.insert(key, l.clone());
        Some(l)
    }

    fn shape(&self, s: &[u16], fmt: usize, underline: bool, strike: bool) -> Option<IDWriteTextLayout> {
        unsafe {
            let l = self.dw.CreateTextLayout(s, &self.fmts[fmt], 100_000.0, self.cell_h).ok()?;
            let range = DWRITE_TEXT_RANGE { startPosition: 0, length: s.len() as u32 };
            if s.first().and_then(|c| char::from_u32(*c as u32)).is_some_and(crate::script::joins) {
                let _ = l.SetFontSize(self.font_pt * 96.0 / 72.0 * self.scale * crate::script::SIZE, range);
            }
            if underline {
                let _ = l.SetUnderline(true, range);
            }
            if strike {
                let _ = l.SetStrikethrough(true, range);
            }
            Some(l)
        }
    }

    /// A word whose letters join (script.rs), for `places` cells, and how much it is pressed together.
    pub fn word(&self, s: &[u16], fmt: usize, places: usize, free: bool) -> Option<(IDWriteTextLayout, f32)> {
        let l = self.make_layout(s, fmt, false, false)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { l.GetMetrics(&mut m) }.ok()?;
        Some((l, crate::script::squeeze(m.width, places, self.cell_w, free)))
    }

    pub fn draw_word(&self, (l, k): &(IDWriteTextLayout, f32), x: f32, y: f32, c: Rgb) {
        let Some(rt) = &self.rt else { return };
        let place = |k: f32| windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: 1.0, M31: self.shifted.get() + x * (1.0 - k), M32: 0.0 };
        if *k < 1.0 {
            unsafe { rt.SetTransform(&place(*k)) };
        }
        self.draw_layout(l, x, y, c);
        if *k < 1.0 {
            unsafe { rt.SetTransform(&place(1.0)) };
        }
    }

    /// Draw a symbol/emoji piece from its cached picture (made on first use).
    pub fn draw_special(&self, s: &[u16], fmt: usize, ul: bool, strike: bool, x: f32, y: f32, c: Rgb) {
        let Some(rt) = &self.rt else { return };
        let key: BmpKey = (
            s.to_vec(),
            fmt as u8 | (ul as u8) << 2 | (strike as u8) << 3,
            (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32,
        );
        let hit = {
            let mut m = self.bmp_cache.borrow_mut();
            if let Some(v) = m.0.get(&key) {
                Some(v.clone())
            } else if let Some(v) = m.1.remove(&key) {
                m.0.insert(key.clone(), v.clone());
                Some(v)
            } else {
                None
            }
        };
        let pic = match hit {
            Some(v) => v,
            None => {
                let Some(l) = self.make_layout(s, fmt, ul, strike) else { return };
                let mut tm = DWRITE_TEXT_METRICS::default();
                unsafe {
                    let _ = l.GetMetrics(&mut tm);
                }
                let w = (tm.widthIncludingTrailingWhitespace + 2.0).ceil().max(1.0);
                let h = self.cell_h.ceil();
                let made = unsafe {
                    let pf = D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED,
                    };
                    let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: w, height: h };
                    (|| -> Option<Pic> {
                        let crt = rt
                            .CreateCompatibleRenderTarget(Some(&size), None, Some(&pf), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)
                            .ok()?;
                        crt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                        let b = crt.CreateSolidColorBrush(&c.f(1.0), None).ok()?;
                        crt.BeginDraw();
                        crt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                        crt.DrawTextLayout(Vector2 { X: 0.0, Y: 0.0 }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                        crt.EndDraw(None, None).ok()?;
                        Some((crt.GetBitmap().ok()?, w, h))
                    })()
                };
                match made {
                    Some(v) => {
                        let mut m = self.bmp_cache.borrow_mut();
                        if m.0.len() > 1500 {
                            m.1 = std::mem::take(&mut m.0);
                        }
                        m.0.insert(key, v.clone());
                        v
                    }
                    None => {
                        self.draw_layout(&l, x, y, c);
                        return;
                    }
                }
            }
        };
        let (x, y) = (x.round(), y.round());
        let dest = D2D_RECT_F { left: x, top: y, right: x + pic.1, bottom: y + pic.2 };
        unsafe { rt.DrawBitmap(&pic.0, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None) };
    }

    pub fn draw_layout(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Rgb) {
        self.draw_layout_a(l, x, y, c, 1.0);
    }

    pub fn draw_layout_a(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Rgb, a: f32) {
        if let Some(rt) = &self.rt {
            unsafe {
                rt.DrawTextLayout(Vector2 { X: x, Y: y }, l, self.brush(c, a), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bitmap file of 2 by 1 dots, blue and red.
    fn two_dots() -> Vec<u8> {
        let mut b = b"BM".to_vec();
        for n in [62u32, 0, 54, 40, 2, 1, 1 | 24 << 16, 0, 8, 0, 0, 0, 0] {
            b.extend(n.to_le_bytes());
        }
        b.extend([255, 0, 0, 0, 0, 255, 0, 0]);
        b
    }

    #[test]
    fn a_picture_leaves_its_file_free() {
        let f = std::env::temp_dir().join(format!("grace-picture-{}.bmp", std::process::id()));
        std::fs::write(&f, two_dots()).unwrap();
        let src = PicSource::File(f.to_string_lossy().into_owned());
        let p = pixels(&src, 100).unwrap();
        assert_eq!((p.size, p.w, p.h, p.bits.clone()), ((2, 1), 2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]));
        // `p` still lives, as a picture on screen does.
        std::fs::write(&f, b"new").unwrap();
        assert!(pixels(&src, 100).is_none(), "not a picture any more");
        std::fs::remove_file(&f).unwrap();
        assert_eq!(p.bits.len(), 8);
        assert!(pixels(&PicSource::Bytes(two_dots()), 100).is_some());
    }

    #[test]
    fn a_huge_file_is_not_read() {
        let f = std::env::temp_dir().join(format!("grace-huge-{}.bmp", std::process::id()));
        std::fs::write(&f, [0; 11]).unwrap();
        let path = f.to_str().unwrap();
        assert_eq!(read_at_most(path, 11).map(|b| b.len()), Some(11));
        assert!(read_at_most(path, 10).is_none());
        std::fs::remove_file(&f).unwrap();
    }
}
