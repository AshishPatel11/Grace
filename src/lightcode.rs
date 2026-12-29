//! The QR code of the sharing card, made of light: round dots on a dark plate, corner marks like
//! Grace's ring, the logo in the middle. The website has the same one (`tools/qr.py` there).
//!
//! Light dots on a dark plate: today's phones read that, some old readers do not. What helps them:
//! - The dots under the logo are left out, and spare data makes up for it (level M or better).
//! - The link is written in capitals. A code packs those tighter: more room for spare data.
//! - The plate and the card around it are dark, so the code has the quiet edge it needs.
//!
//! All sizes here are in dots: 0,0 is the upper left corner of the code, without the plate's edge.

use qrcodegen::{QrCode, QrCodeEcc};
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::{Matrix3x2, Vector2};

use crate::gfx::{Gfx, Rgb};

/// The dark edge around the code, in dots.
const EDGE: f32 = 2.5;
/// The room for the logo, from the middle.
const HOLE: f32 = 3.0;
const LOGO: f32 = 4.7;
/// Half the width of a dot. At 0.5 it would touch the next one.
const DOT: f32 = 0.44;

const PLATE: Rgb = Rgb::hex(0x07090D);
const WHITE: Rgb = Rgb::hex(0xEAF3FF);
const BLUE: Rgb = Rgb::hex(0x9CC8FF);
const TEAL: Rgb = Rgb::hex(0x74EAD6);
const COPPER: Rgb = Rgb::hex(0xFFC795);

/// The code of a link. None: the link is too long for one.
pub fn code(url: &str) -> Option<QrCode> {
    QrCode::encode_text(&spelled(url), QrCodeEcc::Medium).ok()
}

/// In capitals when the link is only a server: for its name they do not matter. In a path they do.
fn spelled(url: &str) -> String {
    let server = url.split_once("://").is_some_and(|(_, r)| !r.trim_end_matches('/').contains(['/', '?', '#', '@']));
    if server { url.to_ascii_uppercase() } else { url.to_string() }
}

/// Whole pixels from one dot to the next, for a plate about `side` wide.
pub fn step(q: &QrCode, side: f32) -> f32 {
    (side / (q.size() as f32 + 2.0 * EDGE)).floor().max(3.0)
}

/// The dark edge in pixels.
pub fn edge(step: f32) -> f32 {
    (EDGE * step).round()
}

/// The width of the plate.
pub fn width(q: &QrCode, step: f32) -> f32 {
    q.size() as f32 * step + 2.0 * edge(step)
}

/// The squares that are drawn as dots: not the three corner marks, and nothing under the logo.
fn dots(q: &QrCode) -> Vec<(i32, i32)> {
    let n = q.size();
    let mid = n as f32 / 2.0;
    let mark = |x: i32, y: i32| (x < 7 || x >= n - 7) && y < 7 || x < 7 && y >= n - 7;
    let logo = |x: i32, y: i32| (x as f32 + 0.5 - mid).hypot(y as f32 + 0.5 - mid) <= HOLE;
    (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).filter(|&(x, y)| q.get_module(x, y) && !mark(x, y) && !logo(x, y)).collect()
}

/// Draws the code of `url` with its upper left corner at `at`.
pub fn draw(g: &Gfx, url: &str, q: &QrCode, step: f32, at: (f32, f32)) {
    let side = width(q, step);
    g.sheet(&format!("{step} {url}"), at, side, side, |t| unsafe { paint(t, q, step, side, g.scale) });
}

unsafe fn paint(t: &ID2D1RenderTarget, q: &QrCode, step: f32, side: f32, scale: f32) -> Result<()> {
    let n = q.size() as f32;
    let at = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let round = |x: f32, y: f32, r: f32| D2D1_ELLIPSE { point: at(x, y), radiusX: r, radiusY: r };
    let stops = |list: &[(f32, D2D1_COLOR_F)]| {
        let list: Vec<_> = list.iter().map(|&(position, color)| D2D1_GRADIENT_STOP { position, color }).collect();
        t.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
    };
    let line = |from: Vector2, to: Vector2, list: &[(f32, D2D1_COLOR_F)]| {
        t.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: from, endPoint: to }, None, &stops(list)?)
    };
    let solid = |c: Rgb, a: f32| t.CreateSolidColorBrush(&c.f(a), None);

    // The plate, with a light behind each corner mark and a faint one in the middle.
    let plate = |inset: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: inset, top: inset, right: side - inset, bottom: side - inset },
        radiusX: 16.0 * scale - inset,
        radiusY: 16.0 * scale - inset,
    };
    t.FillRoundedRectangle(&plate(0.0), &solid(PLATE, 1.0)?);
    let lights = [
        (0.56, 0.56, 0.40, Rgb::hex(0xBED7FF), 0.17),
        (0.20, 0.80, 0.41, Rgb::hex(0x50E2CC), 0.40),
        (0.80, 0.20, 0.41, Rgb::hex(0xFFB270), 0.40),
        (0.20, 0.20, 0.41, Rgb::hex(0x78AFFF), 0.44),
    ];
    for (x, y, reach, c, a) in lights {
        let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: at(x * side, y * side), gradientOriginOffset: at(0.0, 0.0), radiusX: reach * side, radiusY: reach * side };
        t.FillRoundedRectangle(&plate(0.0), &t.CreateRadialGradientBrush(&p, None, &stops(&[(0.0, c.f(a)), (1.0, c.f(0.0))])?)?);
    }
    let rim = scale.round().max(1.0);
    t.DrawRoundedRectangle(&plate(rim / 2.0), &solid(Rgb::hex(0xFFFFFF), 0.13)?, rim, None);

    // From here on in dots.
    let e = edge(step);
    t.SetTransform(&Matrix3x2 { M11: step, M12: 0.0, M21: 0.0, M22: step, M31: e, M32: e });
    let ink = line(at(0.0, n), at(n, 0.0), &[(0.08, TEAL.f(1.0)), (0.5, WHITE.f(1.0)), (0.92, COPPER.f(1.0))])?;
    let dots = dots(q);
    // Its glow reaches only a little into the next square: that one can be a dark one.
    for (r, a) in [(0.72, 0.07), (0.58, 0.14), (DOT, 1.0)] {
        ink.SetOpacity(a);
        for &(x, y) in &dots {
            t.FillEllipse(&round(x as f32 + 0.5, y as f32 + 0.5, r), &ink);
        }
    }
    for (x, y, c) in [(3.5, 3.5, BLUE), (n - 3.5, 3.5, COPPER), (3.5, n - 3.5, TEAL)] {
        let b = solid(c, 1.0)?;
        t.DrawEllipse(&round(x, y, 3.0), &b, 1.0, None);
        t.FillEllipse(&round(x, y, 1.55), &b);
    }

    // The logo: 48 units wide, like assets/logo.
    let (k, from) = (LOGO / 48.0 * step, e + (n - LOGO) / 2.0 * step);
    t.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: from, M32: from });
    let make = t.GetFactory()?;
    let ends = make.CreateStrokeStyle(
        &D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() },
        None,
    )?;
    let half_ring = |a: Vector2, b: Vector2| -> Result<ID2D1PathGeometry> {
        let geo = make.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.BeginFigure(a, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: b,
            size: D2D_SIZE_F { width: 19.0, height: 19.0 },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(geo)
    };
    let blue = line(at(5.0, 30.6), at(33.5, 5.0), &[(0.0, Rgb::hex(0x5F86BF).f(1.0)), (1.0, Rgb::hex(0xB9D6FF).f(1.0))])?;
    t.DrawGeometry(&half_ring(at(6.3, 30.6), at(33.5, 7.5))?, &blue, 6.0, &ends);
    let teal = line(at(43.0, 17.4), at(14.5, 43.0), &[(0.0, Rgb::hex(0x3C9A90).f(1.0)), (1.0, Rgb::hex(0x8FF0E2).f(1.0))])?;
    t.DrawGeometry(&half_ring(at(41.7, 17.4), at(14.5, 40.5))?, &teal, 6.0, &ends);
    let sign = solid(Rgb::hex(0xF2F5FA), 1.0)?;
    for (a, b) in [(at(18.0, 18.4), at(24.0, 24.0)), (at(24.0, 24.0), at(18.0, 29.6))] {
        t.DrawLine(a, b, &sign, 4.2, &ends);
    }
    let cursor = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 26.0, top: 27.3, right: 34.5, bottom: 31.1 }, radiusX: 1.9, radiusY: 1.9 };
    t.FillRoundedRectangle(&cursor, &solid(Rgb::hex(0xEDBB90), 1.0)?);
    t.SetTransform(&Matrix3x2::identity());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "https://9k5n9v0j-3000.inc1.devtunnels.ms";

    #[test]
    fn only_the_name_of_a_server_is_written_in_capitals() {
        assert_eq!(spelled(LINK), "HTTPS://9K5N9V0J-3000.INC1.DEVTUNNELS.MS");
        assert_eq!(spelled("https://a.b/"), "HTTPS://A.B/");
        for u in ["https://a.b/Path", "https://a.b/?q=x", "https://a.b#Top", "https://Me@a.b", "a.b"] {
            assert_eq!(spelled(u), u);
        }
    }

    #[test]
    fn a_link_has_big_dots_and_much_spare_data() {
        let q = code(LINK).unwrap();
        assert!(q.size() <= 29, "{}", q.size());
        // A quarter of the code may be lost. The logo hides much less than that.
        assert!(matches!(q.error_correction_level(), QrCodeEcc::Quartile | QrCodeEcc::High));
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let m = step(&q, 170.0 * scale);
            assert!(m >= 5.0 && m.fract() == 0.0 && (width(&q, m) - 170.0 * scale).abs() < 30.0 * scale, "{scale}: {m}");
        }
    }

    #[test]
    fn the_dots_are_the_code_without_the_marks_and_the_logo() {
        let q = code(LINK).unwrap();
        let (n, dots) = (q.size(), dots(&q));
        assert!(dots.iter().all(|&(x, y)| q.get_module(x, y)));
        let lost = |x: i32, y: i32| q.get_module(x, y) && !dots.contains(&(x, y));
        let mark = |x: i32, y: i32| (x < 7 || x >= n - 7) && y < 7 || x < 7 && y >= n - 7;
        let hidden: Vec<_> = (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).filter(|&(x, y)| lost(x, y) && !mark(x, y)).collect();
        assert!(!hidden.is_empty() && hidden.len() <= 24, "{hidden:?}");
        assert!(hidden.iter().all(|&(x, y)| (x - n / 2).abs() <= 3 && (y - n / 2).abs() <= 3), "{hidden:?}");
    }
}
