//! The medium performance panel (F9), painted in ITZBINAR's look: a rounded navy card with a cyan
//! to violet line along its top; the frame rate large; the frames' times as bars in a rounded
//! well; the sections under small cyan names; each row its label at the left and its value at the
//! right; the memory as rounded bars. Drawn from the rows the panel's sampler makes
//! (`perf::Sampler::panel`), so what it says is the same as the text panel's.

use super::super::panels;
use super::super::{Band, Panel, Tone};
use super::canvas::{Align, Canvas, FIGURES};

/// The panel's width in reference units.
const WIDTH: f32 = 330.0;
const PAD: f32 = 16.0;

const CYAN: [u8; 3] = [34, 211, 238];
const VIOLET: [u8; 3] = [139, 92, 246];
const WHITE: [u8; 3] = [255, 255, 255];
const LABEL: [u8; 3] = [150, 160, 190];
const HITCH: [u8; 3] = [255, 176, 64];
const GENERATED: [u8; 3] = [90, 228, 150];
const FLAG_RED: [u8; 3] = [237, 32, 36];
const FLAG_GREEN: [u8; 3] = [39, 142, 67];
const FLAG_SUN: [u8; 3] = [254, 189, 17];

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t.clamp(0.0, 1.0)).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

fn colour(t: Tone) -> [u8; 3] {
    match t {
        Tone::Dim => LABEL,
        Tone::Value => CYAN,
        other => super::super::tone(other),
    }
}

/// A row's height in reference units.
fn height(band: &Band) -> f32 {
    match band {
        Band::Head => 52.0,
        Band::Bars(_) => 62.0,
        Band::Title => 30.0,
        Band::Rule => 12.0,
        Band::Meter { thick, .. } => f32::from(*thick) * 1.5 + 6.0,
        Band::Plain | Band::Selected => 22.0,
    }
}

/// Text with its middle at `mid` (pixels); its width.
fn put_text(c: &mut Canvas, x: f32, mid: f32, size: f32, weight: i32, rgb: [u8; 3], text: &str) -> f32 {
    let k = c.k;
    let drawn = if weight >= 600 && size <= 18.0 * k { size * FIGURES } else { size };
    let lift = if weight >= 600 { 1.5 * k } else { 0.0 };
    c.text(x, mid - drawn * 0.62 - lift, size, weight, rgb, 1.0, Align::Left, text)
}

fn put_right(c: &mut Canvas, right: f32, mid: f32, size: f32, weight: i32, rgb: [u8; 3], text: &str) -> f32 {
    let w = c.width(size, weight, text);
    put_text(c, right - w, mid, size, weight, rgb, text);
    w
}

/// The panel as a picture, for a screen `screen_h` high.
pub(super) fn paint(panel: &Panel, screen_h: u32) -> Canvas {
    let k = super::small::scale(screen_h) * panels::scale();
    let total: f32 = PAD * 0.75 + panel.rows.iter().map(|r| height(&r.band)).sum::<f32>() + PAD * 0.6;
    let (w, h) = ((WIDTH * k).ceil() as u32, (total * k).ceil() as u32);
    let mut c = Canvas::new(w, h);
    c.k = k;
    let (fw, fh) = (w as f32, h as f32);
    // The card: the panel colour chosen in the menu, from its corners, as solid as asked.
    let corners = panels::background();
    let alpha = (0.35 + 0.65 * panels::opacity()).min(1.0);
    c.rounded((0.0, 0.0, fw, fh), 14.0 * k, alpha, None, |fx, fy| {
        let at = |i: usize| {
            let top = corners[0][i] + (corners[1][i] - corners[0][i]) * fx;
            let bottom = corners[2][i] + (corners[3][i] - corners[2][i]) * fx;
            (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8
        };
        [at(0), at(1), at(2)]
    });
    c.rounded((0.0, 0.0, fw, fh), 14.0 * k, 0.35, Some(1.2 * k), |_, _| CYAN);
    c.rounded((14.0 * k, 0.0, fw - 14.0 * k, 3.0 * k), 1.5 * k, 1.0, None, |fx, _| mix(CYAN, VIOLET, fx));

    let (left, right) = (PAD * k, fw - PAD * k);
    let mut y = PAD * 0.75 * k;
    for row in &panel.rows {
        let rh = height(&row.band) * k;
        let mid = y + rh / 2.0;
        match &row.band {
            Band::Head => {
                // The rate large; frame generation's rate in a green pill; "fps"; the time at the right.
                let mut x = left;
                let mut spans = row.spans.iter();
                if let Some(first) = spans.next() {
                    x += put_text(&mut c, x, mid, 38.0 * k, 600, WHITE, &first.text) + 8.0 * k;
                }
                let rest: Vec<_> = spans.collect();
                let timed = rest.len().checked_sub(1).filter(|&i| rest[i].text.ends_with("ms"));
                for (i, s) in rest.iter().enumerate() {
                    if Some(i) == timed {
                        continue;
                    }
                    if matches!(s.tone, Tone::Rgb(_)) {
                        let t = s.text.trim_matches(|ch| ch == '(' || ch == ')');
                        let tw = c.width(15.0 * k, 600, t);
                        let b = (x, mid - 11.0 * k, x + tw + 14.0 * k, mid + 11.0 * k);
                        c.rounded(b, 11.0 * k, 0.2, None, |_, _| GENERATED);
                        put_text(&mut c, x + 7.0 * k, mid, 15.0 * k, 600, GENERATED, t);
                        x = b.2 + 8.0 * k;
                    } else {
                        x += put_text(&mut c, x, mid + 5.0 * k, 14.0 * k, 400, LABEL, &s.text.to_uppercase()) + 8.0 * k;
                    }
                }
                if let Some(i) = timed {
                    put_right(&mut c, right, mid, 17.0 * k, 600, CYAN, &rest[i].text);
                }
            }
            Band::Bars(bars) => {
                // The frames' times in a well, newest at the right: cyan to violet by height, a
                // hitch amber.
                let well = (left, y + 4.0 * k, right, y + rh - 6.0 * k);
                c.rounded(well, 8.0 * k, 0.07, None, |_, _| WHITE);
                let inner = (well.0 + 6.0 * k, well.1 + 5.0 * k, well.2 - 6.0 * k, well.3 - 4.0 * k);
                let n = bars.len().max(1) as f32;
                let bw = (inner.2 - inner.0) / n;
                for (i, (v, tone)) in bars.iter().enumerate() {
                    let t = f32::from(*v) / 255.0;
                    let bh = ((inner.3 - inner.1) * t).max(1.0 * k);
                    let x0 = inner.0 + i as f32 * bw;
                    let b = (x0 + bw * 0.15, inner.3 - bh, x0 + bw * 0.85, inner.3);
                    let hitch = *tone == Tone::Fixed;
                    c.rounded(b, (bw * 0.35).min(2.0 * k), 1.0, None, |_, fy| {
                        if hitch { HITCH } else { mix(VIOLET, CYAN, fy * 0.5 + (1.0 - t) * 0.5) }
                    });
                }
            }
            Band::Title => {
                let text = row.spans.first().map(|s| s.text.to_uppercase()).unwrap_or_default();
                let tw = put_text(&mut c, left, mid + 2.0 * k, 12.0 * k, 600, CYAN, &text);
                let lx = left + tw + 10.0 * k;
                if lx < right {
                    c.rounded((lx, mid + 1.0 * k, right, mid + 2.0 * k), 0.5 * k, 0.12, None, |_, _| WHITE);
                }
            }
            Band::Rule => {
                c.rounded((left, mid, right, mid + 1.0 * k), 0.5 * k, 0.1, None, |_, _| WHITE);
            }
            Band::Meter { parts, mark, thick } => {
                let t = (f32::from(*thick) * 1.5 * k).max(2.0);
                let (t0, t1) = (y + 2.0 * k, y + 2.0 * k + t);
                c.rounded((left, t0, right, t1), t / 2.0, 0.1, None, |_, _| WHITE);
                let span = right - left;
                let mut x = left;
                for (share, rgb) in parts {
                    let len = span * f32::from(*share) / 65535.0;
                    if len >= 0.5 {
                        let rgb = *rgb;
                        c.rounded((x, t0, (x + len).min(right), t1), (t / 2.0).min(len / 2.0), 1.0, None, move |_, _| rgb);
                    }
                    x += len;
                }
                if let Some(m) = mark {
                    let mx = left + span * f32::from(*m) / 65535.0;
                    c.rounded((mx - 0.8 * k, t0 - 2.0 * k, mx + 0.8 * k, t1 + 2.0 * k), 0.8 * k, 1.0, None, |_, _| WHITE);
                }
            }
            Band::Plain | Band::Selected => {
                if row.spans.len() == 1 && row.spans[0].text == "ITZBINAR EDITION" {
                    // The edition's name with Kurdistan's flag beside it.
                    let iw = put_text(&mut c, left, mid, 13.0 * k, 600, CYAN, "ITZBINAR");
                    put_text(&mut c, left + iw + 5.0 * k, mid, 13.0 * k, 400, LABEL, "EDITION");
                    let (fx, fwd, fhh) = (right - 24.0 * k, 24.0 * k, 4.0 * k);
                    let fy = mid - 1.5 * fhh;
                    c.rounded((fx, fy, fx + fwd, fy + fhh), 0.0, 1.0, None, |_, _| FLAG_RED);
                    c.rounded((fx, fy + fhh, fx + fwd, fy + 2.0 * fhh), 0.0, 1.0, None, |_, _| WHITE);
                    c.rounded((fx, fy + 2.0 * fhh, fx + fwd, fy + 3.0 * fhh), 0.0, 1.0, None, |_, _| FLAG_GREEN);
                    let r = fhh * 0.42;
                    c.rounded((fx + fwd / 2.0 - r, mid - r, fx + fwd / 2.0 + r, mid + r), r, 1.0, None, |_, _| FLAG_SUN);
                } else {
                    let mut spans = row.spans.iter();
                    if let Some(first) = spans.next() {
                        if first.column == 0 {
                            put_text(&mut c, left, mid, 14.0 * k, 400, colour(first.tone), &first.text);
                        } else {
                            put_right(&mut c, right, mid, 14.0 * k, 600, colour(first.tone), &first.text);
                        }
                    }
                    let values: Vec<_> = spans.collect();
                    let mut r = right;
                    for s in values.iter().rev() {
                        r -= put_right(&mut c, r, mid, 14.0 * k, 600, colour(s.tone), &s.text) + 8.0 * k;
                    }
                }
            }
        }
        y += rh;
    }
    c
}
