//! The small performance panel, in ITZBINAR's look: a rounded card with a cyan to violet bar at
//! its left, the frame rate large, frame generation's rate in a green pill, then unless hidden
//! the frame time and the 1 % low.

use super::super::panels::{self, Part};
use super::canvas::{Align, Canvas, FIGURES};
use super::paint::Snapshot;

/// The reference's height: layouts are drawn for a screen of this many pixels and scaled to the
/// screen's own.
const REF_H: f32 = 941.0;

const CYAN: [u8; 3] = [34, 211, 238];
const VIOLET: [u8; 3] = [139, 92, 246];
const WHITE: [u8; 3] = [255, 255, 255];
const LABEL: [u8; 3] = [150, 160, 190];
const GENERATED: [u8; 3] = [90, 228, 150];

/// Reference units to pixels for a screen `height` high.
pub(super) fn scale(height: u32) -> f32 {
    (height as f32 / REF_H).max(0.5)
}

/// A piece of the line: its text, weight, colour and size (reference units); a pill when green.
struct Piece {
    text: String,
    weight: i32,
    colour: [u8; 3],
    size: f32,
    /// The room before it.
    gap: f32,
}

fn piece(text: impl Into<String>, weight: i32, colour: [u8; 3], size: f32, gap: f32) -> Piece {
    Piece { text: text.into(), weight, colour, size, gap }
}

/// The small panel for a screen `height` high.
pub(super) fn paint(s: &Snapshot, height: u32) -> Canvas {
    let k = scale(height) * panels::scale();
    let mut parts = vec![
        piece(if s.fps > 0.0 { format!("{:.0}", s.fps) } else { "--".into() }, 600, WHITE, 22.0, 0.0),
        piece("FPS", 400, LABEL, 12.0, 5.0),
    ];
    if s.generation.0 > 1 {
        parts.push(piece(format!("FG {:.0}", s.screen_fps), 600, GENERATED, 14.0, 12.0));
    }
    if panels::shows(Part::SmallDetail) {
        parts.push(piece(format!("{:.1}", s.frame_ms), 600, CYAN, 17.0, 16.0));
        parts.push(piece("MS", 400, LABEL, 12.0, 4.0));
        if s.counted {
            parts.push(piece("1%", 400, LABEL, 12.0, 14.0));
            parts.push(piece(format!("{:.0}", s.low1_fps), 600, WHITE, 17.0, 4.0));
        }
    }
    let (h_units, left, pad) = (40.0f32, 20.0f32, 14.0f32);
    // Measured first, then drawn on a picture as wide as it takes.
    let mut probe = Canvas::new(1, 1);
    probe.k = k;
    let widths: Vec<f32> = parts
        .iter()
        .map(|p| {
            let w = probe.width(p.size * k, p.weight, &p.text) / k;
            if p.colour == GENERATED { w + 14.0 } else { w }
        })
        .collect();
    let total = left + parts.iter().zip(&widths).map(|(p, w)| p.gap + w).sum::<f32>() + pad;
    let (w, h) = ((total * k).ceil() as u32, (h_units * k).ceil() as u32);
    let mut c = Canvas::new(w, h);
    c.k = k;
    let (fw, fh) = (w as f32, h as f32);
    let corners = panels::background();
    let alpha = (0.35 + 0.65 * panels::opacity()).min(1.0);
    c.rounded((0.0, 0.0, fw, fh), 12.0 * k, alpha, None, |fx, fy| {
        let at = |i: usize| {
            let top = corners[0][i] + (corners[1][i] - corners[0][i]) * fx;
            let bottom = corners[2][i] + (corners[3][i] - corners[2][i]) * fx;
            (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8
        };
        [at(0), at(1), at(2)]
    });
    c.rounded((0.0, 0.0, fw, fh), 12.0 * k, 0.35, Some(1.2 * k), |_, _| CYAN);
    c.rounded((7.0 * k, 9.0 * k, 10.5 * k, fh - 9.0 * k), 1.75 * k, 1.0, None, |_, fy| {
        let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * fy).round() as u8;
        [m(CYAN[0], VIOLET[0]), m(CYAN[1], VIOLET[1]), m(CYAN[2], VIOLET[2])]
    });
    let mid = fh / 2.0;
    let mut x = left * k;
    for (p, pw) in parts.iter().zip(&widths) {
        x += p.gap * k;
        let size = p.size * k;
        let drawn = if p.weight >= 600 && size <= 18.0 * k { size * FIGURES } else { size };
        let lift = if p.weight >= 600 { 1.5 * k } else { 0.0 };
        // Labels sit on the figures' line, a little lower than their middle.
        let at = if p.weight < 600 { mid + 3.0 * k } else { mid };
        if p.colour == GENERATED {
            let b = (x, mid - 11.0 * k, x + pw * k, mid + 11.0 * k);
            c.rounded(b, 11.0 * k, 0.2, None, |_, _| GENERATED);
            c.text(x + 7.0 * k, at - drawn * 0.62 - lift, size, p.weight, p.colour, 1.0, Align::Left, &p.text);
        } else {
            c.text(x, at - drawn * 0.62 - lift, size, p.weight, p.colour, 1.0, Align::Left, &p.text);
        }
        x += pw * k;
    }
    c
}
