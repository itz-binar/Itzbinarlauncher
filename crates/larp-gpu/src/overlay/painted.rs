//! The small performance panel, painted: the frame thread only records frame times ([`frame`]); a
//! thread of its own paints the panel twice a second (GDI, Windows' own fonts) into a picture the
//! overlay blends over the output. The drawing is the author's own, ported from his panels for
//! VIctory and Darner (`painted/*`).

mod canvas;
mod medium;
mod paint;
mod small;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use paint::Snapshot;

/// How often the panel is painted anew.
const EVERY: Duration = Duration::from_millis(500);
/// What the 1 % low is of.
const MINUTE_MS: f64 = 60_000.0;
/// After the panel opens, frames are not counted for this long (the first frames after a load or
/// a switch are not the game's usual ones).
const WARM_MS: f64 = 2000.0;
/// The shortest while a rate is figured over.
const MIN_RATE_MS: f64 = 100.0;

/// The output's size the panel was last asked for, as `width << 32 | height` (0: not yet).
static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// The frames recorded while the panel shows.
struct Recorder {
    start: Instant,
    /// The last minute's counted frames: when each ended (ms since `start`) and its time.
    minute: VecDeque<(f64, f32)>,
    /// The presents' count and the time at the last paint, and the title's frames since.
    counts: (u64, f64, u32),
    last_paint: f64,
    /// When the last frame was noted.
    last_frame: Option<Instant>,
    to_paint: Sender<Snapshot>,
}

static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);

/// One of the title's frames reached the host's present, while the small panel shows.
pub(super) fn frame(presents: u64) {
    let mut held = RECORDER.lock().unwrap_or_else(|e| e.into_inner());
    // The size is read again under the lock that hiding the panel takes: a present that read it
    // before F9 turned the panel off must not make a record (and a thread) anew.
    if super::perf::size() != super::perf::Size::Small {
        return;
    }
    let r = held.get_or_insert_with(|| Recorder {
        start: Instant::now(),
        minute: VecDeque::new(),
        counts: (presents, 0.0, 0),
        last_paint: -1e9,
        last_frame: None,
        to_paint: painter(),
    });
    let at = Instant::now();
    let now = at.duration_since(r.start).as_secs_f64() * 1000.0;
    // (The time since the last frame: none at the first.)
    let ms = r
        .last_frame
        .replace(at)
        .map_or(0.0, |last| at.duration_since(last).as_secs_f32() * 1000.0);
    r.counts.2 += 1;
    if ms > 0.0 && now >= WARM_MS {
        r.minute.push_back((now, ms));
        while r.minute.front().is_some_and(|f| now - f.0 > MINUTE_MS) {
            r.minute.pop_front();
        }
    }
    // (Not at the first frames: a rate over a few milliseconds is not one.)
    if now - r.last_paint < EVERY.as_secs_f64() * 1000.0 || now - r.counts.1 < MIN_RATE_MS {
        return;
    }
    r.last_paint = now;
    let snapshot = r.snapshot(now, presents);
    let _ = r.to_paint.send(snapshot);
}

/// The medium panel's painter thread, given the newest rows (`perf`'s sampler, four times a second).
static MEDIUM: Mutex<Option<Sender<super::Panel>>> = Mutex::new(None);

/// The medium panel's rows as they stand: painted on the medium painter's thread and shown in the
/// corner while the panel is medium.
pub(super) fn medium(panel: super::Panel) {
    let mut held = MEDIUM.lock().unwrap_or_else(|e| e.into_inner());
    let to = held.get_or_insert_with(|| {
        let (to, from) = std::sync::mpsc::channel::<super::Panel>();
        let _ = std::thread::Builder::new().name("larp-perf-medium".into()).spawn(move || medium_loop(from));
        to
    });
    if to.send(panel).is_err() {
        *held = None;
    }
}

fn medium_loop(from: Receiver<super::Panel>) {
    while let Ok(mut p) = from.recv() {
        // Only the newest.
        while let Ok(newer) = from.try_recv() {
            p = newer;
        }
        let (_, height) = output();
        let canvas = medium::paint(&p, height);
        let strip = Arc::new((canvas.w, canvas.h, straight(&canvas.px)));
        // Under the record's lock, which a change of size takes: a picture made as the panel is
        // hidden or made small is not shown after.
        let _held = RECORDER.lock().unwrap_or_else(|e| e.into_inner());
        if super::perf::size() == super::perf::Size::Medium {
            super::show_painted_in_corner(shows(strip));
        }
    }
}

/// F9 or the menu changed the panel's size to `size`: the record goes with the panel.
pub(super) fn sized(size: super::perf::Size) {
    // Under the record's lock, with the painting thread's showing the picture: what it paints for
    // the size left is not shown after this.
    let mut held = RECORDER.lock().unwrap_or_else(|e| e.into_inner());
    if size != super::perf::Size::Small {
        *held = None;
    }
    if size == super::perf::Size::Off {
        super::hide_corner();
    }
}

impl Recorder {
    fn snapshot(&mut self, now: f64, presents: u64) -> Snapshot {
        // Rates over the last paint's while.
        let (presents0, at0, frames) = self.counts;
        let secs = ((now - at0) / 1000.0).max(0.001);
        let title = f64::from(frames) / secs;
        let screen = (presents - presents0) as f64 / secs;
        self.counts = (presents, now, 0);
        let lows = super::perf::frame_lows(self.minute.iter().map(|f| f.1));
        let (times, _, amd, streamline) = super::perf::generation();
        let (_, height) = output();
        Snapshot {
            fps: title,
            frame_ms: if title > 0.0 { 1000.0 / title } else { 0.0 },
            low1_fps: lows.map_or(0.0, |[ms, _, _]| 1000.0 / f64::from(ms)),
            generation: (times, amd),
            // (Through Streamline our presents are the title's: the generated ones are its own.)
            screen_fps: if times > 1 && streamline {
                title * f64::from(times)
            } else if times > 1 {
                screen
            } else {
                title
            },
            counted: lows.is_some(),

            height,
        }
    }
}

fn output() -> (u32, u32) {
    match OUTPUT.load(Ordering::Relaxed) {
        0 => (1920, 1080),
        v => ((v >> 32) as u32, v as u32),
    }
}

/// A painted picture: its size and straight-alpha pixels.
type Strip = Arc<(u32, u32, Vec<[u8; 4]>)>;

/// Starts the painting thread; it ends when the recorder (the sender) goes.
fn painter() -> Sender<Snapshot> {
    let (to, from) = std::sync::mpsc::channel::<Snapshot>();
    let _ = std::thread::Builder::new()
        .name("larp-perf-panel".into())
        .spawn(move || paint_loop(from));
    to
}

fn paint_loop(from: Receiver<Snapshot>) {
    while let Ok(mut s) = from.recv() {
        // Only the newest.
        while let Ok(newer) = from.try_recv() {
            s = newer;
        }
        if RECORDER.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            continue;
        }
        // (The card, its colour and how solid it is are the panel's own: `small::paint`.)
        let canvas = small::paint(&s, s.height);
        let strip = Arc::new((canvas.w, canvas.h, straight(&canvas.px)));
        // Under the record's lock, which a change of size takes: a picture made as the panel is
        // hidden is not shown after.
        let held = RECORDER.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_some() && super::perf::size() == super::perf::Size::Small {
            super::show_painted_in_corner(shows(strip));
        }
    }
}

/// Premultiplied RGBA bytes as straight-alpha pixels.
fn straight(px: &[u8]) -> Vec<[u8; 4]> {
    px.chunks_exact(4)
        .map(|p| {
            let a = p[3];
            if a == 0 {
                [0, 0, 0, 0]
            } else {
                let un =
                    |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
                [un(p[0]), un(p[1]), un(p[2]), a]
            }
        })
        .collect()
}

/// A painter for the overlay giving `strip`, if it was painted for that output.
fn shows(strip: Strip) -> super::Painter {
    let painted_for = output();
    Arc::new(move |w, h| {
        OUTPUT.store((u64::from(w) << 32) | u64::from(h), Ordering::Relaxed);
        // (Whether it fits is the overlay's to say, once squeezed as the picture is.)
        ((w, h) == painted_for && strip.1 > 0).then(|| (strip.0, strip.1, strip.2.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorder with `frames` counted frames in its last minute, as 10 ms ones.
    fn recorder_with(frames: usize) -> Recorder {
        let (to_paint, _) = std::sync::mpsc::channel();
        Recorder {
            start: Instant::now(),
            minute: (0..frames).map(|i| (i as f64, 10.0)).collect(),
            counts: (0, 0.0, 0),
            last_paint: -1e9,
            last_frame: None,
            to_paint,
        }
    }

    /// The 1 % low is shown from 100 frames and includes the whole slow tail.
    #[test]
    fn low_needs_enough_frames() {
        assert!(!recorder_with(0).snapshot(1000.0, 0).counted);
        assert!(!recorder_with(1).snapshot(1000.0, 0).counted);
        assert!(!recorder_with(99).snapshot(1000.0, 0).counted);
        assert!(recorder_with(100).snapshot(1000.0, 0).counted);
        let mut r = recorder_with(200);
        r.minute[0].1 = 90.0;
        assert_eq!(r.snapshot(2000.0, 0).low1_fps, 20.0);
    }

    /// The panel over a grey picture, at several screens' sizes, written where
    /// `LARP_PANEL_PICTURES` says (nothing is written without it).
    #[test]
    fn pictures() {
        let Some(dir) = std::env::var_os("LARP_PANEL_PICTURES") else {
            return;
        };
        for (w, h) in [
            (1280u32, 720u32),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
            (2560, 1600),
        ] {
            let s = Snapshot {
                fps: 60.0,
                frame_ms: 16.7,
                low1_fps: 56.0,
                generation: (2, false),
                screen_fps: 120.0,
                counted: true,
                height: h,
            };
            let canvas = small::paint(&s, h);
            let shown = straight(&canvas.px);
            let mut px = vec![[70u8, 80, 90]; (w * h) as usize];
            let (x0, y0) =
                super::super::panels::place((canvas.w, canvas.h), (w, h), (14 * h).div_ceil(941));
            for y in 0..canvas.h.min(h.saturating_sub(y0)) {
                for x in 0..canvas.w.min(w.saturating_sub(x0)) {
                    let [r, g, b, a] = shown[(y * canvas.w + x) as usize];
                    let d = &mut px[((y0 + y) * w + x0 + x) as usize];
                    let mix = |o: u8, c: u8| {
                        ((u32::from(c) * u32::from(a) + u32::from(o) * (255 - u32::from(a))) / 255)
                            as u8
                    };
                    *d = [mix(d[0], r), mix(d[1], g), mix(d[2], b)];
                }
            }
            let mut out = format!("P6 {w} {h} 255\n").into_bytes();
            out.extend(px.iter().flatten());
            std::fs::write(
                std::path::Path::new(&dir).join(format!("small-{w}x{h}.ppm")),
                out,
            )
            .expect("written");
        }
        // The medium panel at 1080p, from rows as its sampler makes them.
        let canvas = medium::paint(&sample_medium(), 1080);
        let shown = straight(&canvas.px);
        let (w, h) = (canvas.w + 40, canvas.h + 40);
        let mut px = vec![[70u8, 80, 90]; (w * h) as usize];
        for y in 0..canvas.h {
            for x in 0..canvas.w {
                let [r, g, b, a] = shown[(y * canvas.w + x) as usize];
                let d = &mut px[((y + 20) * w + x + 20) as usize];
                let mix = |o: u8, c: u8| ((u32::from(c) * u32::from(a) + u32::from(o) * (255 - u32::from(a))) / 255) as u8;
                *d = [mix(d[0], r), mix(d[1], g), mix(d[2], b)];
            }
        }
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        out.extend(px.iter().flatten());
        std::fs::write(std::path::Path::new(&dir).join("medium.ppm"), out).expect("written");
    }

    fn sample_medium() -> super::super::Panel {
        use super::super::{Band, Panel, Row, Span, Tone};
        let sp = |column: u16, text: &str, tone: Tone| Span { column, text: text.into(), tone };
        let line = |l: &str, v: &str, t: Tone| Row { band: Band::Plain, spans: vec![sp(0, l, Tone::Dim), sp(30, v, t)] };
        let title = |n: &str| Row { band: Band::Title, spans: vec![sp(0, n, Tone::Heading)] };
        let bars = (0..90u32)
            .map(|i| {
                let v = 120 + ((i * 37) % 60) as u8;
                if i % 23 == 7 { (250u8, Tone::Fixed) } else { (v, Tone::Value) }
            })
            .collect();
        let meter = |parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8| Row { band: Band::Meter { parts, mark, thick }, spans: Vec::new() };
        Panel {
            columns: 34,
            rows: vec![
                Row { band: Band::Head, spans: vec![sp(0, "32", Tone::Heading), sp(5, "(63)", Tone::Rgb([132, 204, 148])), sp(10, "fps", Tone::Dim), sp(26, "31.7 ms", Tone::Value)] },
                Row { band: Band::Bars(bars), spans: Vec::new() },
                title("Frames"),
                line("1% low", " 12 fps   84.8 ms", Tone::Value),
                line("0.1% low", " 10 fps    101 ms", Tone::Value),
                line("longest", "  9 fps    115 ms", Tone::Dim),
                line("GPU", "95%  0 MB/frame", Tone::Value),
                title("Memory"),
                line("Commit", "23.3 GB", Tone::Value),
                line("VRAM", "9.9 / 11.2 / 15.6 GB", Tone::Value),
                meter(vec![(16000, [255, 146, 72]), (14000, [84, 92, 110]), (9000, [86, 156, 255]), (8000, [96, 206, 124])], Some(60000), 4),
                Row { band: Band::Plain, spans: vec![sp(0, "texture objects", Tone::Rgb([255, 146, 72])), sp(30, "2.5 GB", Tone::Text)] },
                meter(vec![(16000, [255, 146, 72])], None, 2),
                Row { band: Band::Plain, spans: vec![sp(0, "streamed textures", Tone::Rgb([86, 156, 255])), sp(30, "1.4 GB", Tone::Text)] },
                meter(vec![(9000, [86, 156, 255])], None, 2),
                title("Shaders"),
                line("pipelines", "6709", Tone::Value),
                line("in card", "1833 / 9600", Tone::Value),
                line("given back", "0", Tone::Now),
                line("smart LRU", "0 back", Tone::Value),
                Row { band: Band::Rule, spans: Vec::new() },
                Row { band: Band::Plain, spans: vec![sp(0, "ITZBINAR EDITION", Tone::Rgb([170, 120, 255]))] },
            ],
        }
    }
}
