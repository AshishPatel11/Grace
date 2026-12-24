//! Colours for the terminal and the window around it.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb as VRgb};

use crate::gfx::Rgb;

pub const BG: Rgb = Rgb::hex(0x14161B);
pub const FG: Rgb = Rgb::hex(0xD7DAE0);
pub const BAR: Rgb = Rgb::hex(0x0E1014);
pub const TAB_HOVER: Rgb = Rgb::hex(0x1B1E25);
pub const BORDER: Rgb = Rgb::hex(0x262A33);
pub const TEXT: Rgb = Rgb::hex(0xC9CDD4);
pub const TEXT_DIM: Rgb = Rgb::hex(0x7D838E);
/// Grace's copper, as in its logo. (Claude's own orange belongs to Claude.)
pub const ACCENT: Rgb = Rgb::hex(0xEDBB90);
pub const GREEN: Rgb = Rgb::hex(0x3FB950);
pub const AMBER: Rgb = Rgb::hex(0xD8A03A);
pub const RED: Rgb = Rgb::hex(0xF0605A);
pub const BLUE: Rgb = Rgb::hex(0x5BA4F5);
pub const SELECTION: Rgb = Rgb::hex(0x2F4A73);
pub const CURSOR: Rgb = Rgb::hex(0xE6E8EC);
pub const CARD: Rgb = Rgb::hex(0x1B1E25);
/// Claude's chat (see chat.rs): code boxes, inline code, "---" lines, headings.
pub const CODE_BG: Rgb = Rgb::hex(0x1C1F27);
pub const CODE_HEAD: Rgb = Rgb::hex(0x242832);
pub const PILL: Rgb = Rgb::hex(0x2A2F3D);
pub const RULE: Rgb = Rgb::hex(0x3A3F4B);
/// The link under the mouse: highlight and underline.
pub const LINK_HOVER: Rgb = Rgb::hex(0x6CB6FF);
pub const HEAD_TEXT: Rgb = Rgb::hex(0xF4F5F7);
/// The window's own thin edge.
pub const TAB_EDGE: Rgb = Rgb::hex(0x2E333D);
/// The page is a card on the window's darker base: its edge.
pub const PAGE_EDGE: Rgb = Rgb::hex(0x22262E);
/// The open tab, in the strip and in the sidebar.
pub const TAB_ON: Rgb = Rgb::hex(0x272C36);

const ANSI: [u32; 16] = [
    0x2A2E36, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xD7DAE0, //
    0x5C6370, 0xF07A84, 0xA9D88A, 0xF0CF8F, 0x7CC0F7, 0xD490E8, 0x6CC9D4, 0xF4F5F7,
];

pub fn indexed(i: u8) -> Rgb {
    let i = i as usize;
    if i < 16 {
        return Rgb::hex(ANSI[i]);
    }
    if i < 232 {
        let n = i - 16;
        let v = |x: usize| if x == 0 { 0 } else { (55 + x * 40) as u8 };
        return Rgb(v(n / 36), v((n / 6) % 6), v(n % 6));
    }
    let g = (8 + (i - 232) * 10) as u8;
    Rgb(g, g, g)
}

/// Colour for one of alacritty's 269 colour slots.
pub fn slot(i: usize) -> Rgb {
    match i {
        0..=255 => indexed(i as u8),
        256 => FG,
        257 => BG,
        258 => CURSOR,
        259..=266 => indexed((i - 259) as u8).mix(BG, 0.34),
        267 => Rgb::hex(0xF4F5F7),
        _ => FG.mix(BG, 0.34),
    }
}

pub fn resolve(c: Color, colors: &Colors) -> Rgb {
    let from = |v: Option<VRgb>| v.map(|r| Rgb(r.r, r.g, r.b));
    match c {
        Color::Spec(r) => Rgb(r.r, r.g, r.b),
        Color::Named(n) => from(colors[n as usize]).unwrap_or_else(|| slot(n as usize)),
        Color::Indexed(i) => from(colors[i as usize]).unwrap_or_else(|| indexed(i)),
    }
}

/// How well `a` can be read on `b`: 1 = not at all, 21 = black on white. Small text needs 4.5.
#[cfg(test)]
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let part = |v: u8| match v as f32 / 255.0 {
        v if v <= 0.03928 => v / 12.92,
        v => ((v + 0.055) / 1.055).powf(2.4),
    };
    let light = |c: Rgb| 0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2) + 0.05;
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

pub fn is_default_bg(c: Color) -> bool {
    matches!(c, Color::Named(NamedColor::Background))
}

pub fn to_vrgb(c: Rgb) -> VRgb {
    VRgb { r: c.0, g: c.1, b: c.2 }
}
