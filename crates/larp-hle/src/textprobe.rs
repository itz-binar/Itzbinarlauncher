//! ITZBINAR TEXT PROBE: finds where the title's own text (menus, subtitles,
//! help, mission text) comes from, as the first step of a Kurdish
//! translation. Read-only: it never changes a byte the title reads.
//!
//! `LARP_TEXT_PROBE=<folder>` (or `1`: `text-probe` beside the working
//! directory). Every buffer the title's reads produce — DirectStorage
//! requests once inflated, and `ReadFile` — is looked at once by a cheap
//! scan; one that holds text written for people (sentences, GTA format
//! tokens such as `~s~`, `~INPUT_`, text-table magics) is copied to a
//! writer thread, which saves it to the folder with a line in `report.txt`:
//! where it came from (file, offset, title address), its size, its first
//! bytes, how its strings are encoded and a few samples. Those dumps tell
//! the next step how the title keeps its text, so it can be replaced where
//! the title reads it. Off (nothing scanned, nothing kept) unless set.

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Buffers smaller than this hold no text table worth a look.
const MIN_LEN: usize = 256;
/// Larger ones are scanned in their first this many bytes only.
const SCAN_LEN: usize = 32 << 20;
/// A string counts from this many characters.
const MIN_RUN: usize = 8;
/// At most this many buffers are saved in a run, and this many bytes.
const MAX_DUMPS: u64 = 600;
const MAX_BYTES: u64 = 400 << 20;
/// Samples written per buffer.
const SAMPLES: usize = 10;

/// What the scan found in one buffer.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Found {
    /// Strings that read as text for people (a space, mostly letters, vowels).
    pub sentences: usize,
    /// GTA's format tokens (`~s~`, `~INPUT_…~`, `~HUD_COLOUR…`, `~n~`, `~a~`, `~1~`).
    pub tokens: usize,
    /// UTF-16LE strings that read as text for people.
    pub wide: usize,
    /// Bytes in those strings.
    pub text_bytes: usize,
    /// A known text-table magic at the start, if any.
    pub magic: Option<&'static str>,
    pub samples: Vec<String>,
}

impl Found {
    /// Whether the buffer is worth keeping: a magic, GTA tokens, or many
    /// sentences that are a fair part of it.
    pub fn is_text(&self, len: usize) -> bool {
        self.magic.is_some()
            || self.tokens >= 3
            || (self.sentences + self.wide >= 12 && self.text_bytes * 50 >= len.min(SCAN_LEN))
    }

    pub fn encoding(&self) -> &'static str {
        match (self.sentences > 0, self.wide > 0) {
            (true, true) => "utf8+utf16",
            (false, true) => "utf16le",
            _ => "utf8",
        }
    }
}

/// Text-table magics: GTA V's GXT2 (both byte orders) and its parts, and
/// RAGE's string-table names that may come again.
const MAGICS: &[(&[u8], &str)] = &[
    (b"2TXG", "GXT2"),
    (b"GXT2", "GXT2-be"),
    (b"TKEY", "TKEY"),
    (b"TDAT", "TDAT"),
    (b"GXT", "GXT"),
    (b"STBL", "STBL"),
    (b"\xEF\xBB\xBF", "utf8-bom"),
    (b"\xFF\xFE", "utf16-bom"),
];

/// Whether `run` reads as text for people.
fn sentence(run: &[u8]) -> bool {
    let mut letters = 0;
    let mut spaces = 0;
    let mut vowels = 0;
    let mut lower = 0;
    for &b in run {
        match b {
            b'a' | b'e' | b'i' | b'o' | b'u' => {
                letters += 1;
                vowels += 1;
                lower += 1
            }
            b'a'..=b'z' => {
                letters += 1;
                lower += 1
            }
            b'A'..=b'Z' => letters += 1,
            b' ' => spaces += 1,
            _ => {}
        }
    }
    spaces >= 1 && lower * 2 >= letters && vowels * 8 >= lower && letters * 10 >= run.len() * 6
}

/// English text, as the title writes it (an accented letter ends a string:
/// the scan only has to find the tables, not every string in them).
fn printable(b: u8) -> bool {
    (0x20..0x7F).contains(&b) || b == b'\n'
}

/// Counts GTA format tokens in `run`.
fn tokens(run: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while let Some(at) = run[i..].iter().position(|&b| b == b'~') {
        let s = i + at + 1;
        let Some(end) = run[s..].iter().take(40).position(|&b| b == b'~') else { break };
        let body = &run[s..s + end];
        let known = matches!(body, b"s" | b"n" | b"a" | b"r" | b"g" | b"b" | b"y" | b"p" | b"o" | b"c" | b"m" | b"h" | b"1" | b"z" | b"w")
            || body.starts_with(b"INPUT_")
            || body.starts_with(b"HUD_COLOUR")
            || body.starts_with(b"BLIP_");
        if known {
            n += 1;
            i = s + end + 1;
        } else {
            i = s;
        }
        if i >= run.len() {
            break;
        }
    }
    n
}

fn sample(run: &[u8]) -> String {
    let s = String::from_utf8_lossy(&run[..run.len().min(160)]);
    s.replace(['\n', '\r', '\t'], " ")
}

/// The scan: one pass for byte strings, one for UTF-16LE.
pub fn scan(bytes: &[u8]) -> Found {
    let bytes = &bytes[..bytes.len().min(SCAN_LEN)];
    let mut f = Found {
        magic: MAGICS.iter().find(|(m, _)| bytes.starts_with(m)).map(|(_, n)| *n),
        ..Found::default()
    };
    let mut start = 0;
    for i in 0..=bytes.len() {
        if i < bytes.len() && printable(bytes[i]) {
            continue;
        }
        let run = &bytes[start..i];
        start = i + 1;
        if run.len() < MIN_RUN {
            continue;
        }
        let t = tokens(run);
        f.tokens += t;
        if sentence(run) || t > 0 {
            f.sentences += 1;
            f.text_bytes += run.len();
            if f.samples.len() < SAMPLES {
                f.samples.push(sample(run));
            }
        }
    }
    // UTF-16LE: ASCII characters with a zero high byte, at either alignment;
    // only where a sample of the buffer has such pairs at all.
    let pairs = bytes.chunks(4096).step_by(16).flat_map(|c| c.windows(4).step_by(2)).filter(|w| w[1] == 0 && w[3] == 0 && w[0].is_ascii_alphabetic() && w[2].is_ascii_alphabetic()).take(8).count();
    for align in (0..2).filter(|_| pairs >= 8) {
        let mut run: Vec<u8> = Vec::new();
        for i in (align..=bytes.len()).step_by(2) {
            let ascii = i + 1 < bytes.len() && bytes[i + 1] == 0 && (0x20..0x7F).contains(&bytes[i]);
            if ascii {
                run.push(bytes[i]);
            } else {
                if run.len() >= MIN_RUN && sentence(&run) {
                    f.wide += 1;
                    f.text_bytes += run.len() * 2;
                    if f.samples.len() < SAMPLES {
                        f.samples.push(format!("[u16] {}", sample(&run)));
                    }
                }
                run.clear();
            }
        }
    }
    f
}

/// A cheap fingerprint: the length and an FNV hash of up to 64 KiB spread
/// over the buffer (a buffer read again is kept once).
fn fingerprint(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ bytes.len() as u64;
    let step = (bytes.len() / 65536).max(1);
    for &b in bytes.iter().step_by(step).take(65536) {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Where a buffer came from, for the report.
#[derive(Debug, Clone)]
pub struct Origin {
    /// `dstorage-zlib`, `dstorage-plain`, `readfile`.
    pub how: &'static str,
    pub file: String,
    pub offset: u64,
    /// The title address the bytes went to.
    pub address: usize,
}

struct Job {
    origin: Origin,
    found: Found,
    bytes: Vec<u8>,
    at: f32,
}

struct Probe {
    dir: PathBuf,
    tx: Mutex<SyncSender<Job>>,
    seen: Mutex<HashSet<u64>>,
    kept: AtomicU64,
    bytes: AtomicU64,
    start: Instant,
}

fn probe() -> Option<&'static Probe> {
    static PROBE: OnceLock<Option<Probe>> = OnceLock::new();
    PROBE
        .get_or_init(|| {
            let v = std::env::var("LARP_TEXT_PROBE").ok()?;
            let v = v.trim();
            if v.is_empty() || v == "0" {
                return None;
            }
            let dir = if v == "1" { PathBuf::from("text-probe") } else { PathBuf::from(v) };
            if let Err(error) = std::fs::create_dir_all(&dir) {
                tracing::warn!(dir = %dir.display(), %error, "ITZBINAR TEXT PROBE: no folder for the report; off");
                return None;
            }
            let (tx, rx) = sync_channel::<Job>(32);
            let writer_dir = dir.clone();
            std::thread::Builder::new()
                .name("itzbinar text probe".into())
                .spawn(move || write_jobs(writer_dir, rx))
                .ok()?;
            tracing::info!(dir = %dir.display(), "ITZBINAR TEXT PROBE: looking for the title's text (read-only)");
            Some(Probe {
                dir,
                tx: Mutex::new(tx),
                seen: Mutex::new(HashSet::new()),
                kept: AtomicU64::new(0),
                bytes: AtomicU64::new(0),
                start: Instant::now(),
            })
        })
        .as_ref()
}

/// Whether the probe is on (one load when it is not).
pub fn on() -> bool {
    probe().is_some()
}

/// Looks at bytes the title just read. Never blocks the read for long: the
/// scan is linear, and a kept buffer is copied and handed to the writer
/// (dropped, not waited for, when the writer is behind).
pub fn observe(origin: impl FnOnce() -> Origin, bytes: &[u8]) {
    let Some(p) = probe() else { return };
    if bytes.len() < MIN_LEN || p.kept.load(Ordering::Relaxed) >= MAX_DUMPS {
        return;
    }
    let found = scan(bytes);
    if !found.is_text(bytes.len()) {
        return;
    }
    if !p.seen.lock().unwrap_or_else(|e| e.into_inner()).insert(fingerprint(bytes)) {
        return;
    }
    let total = p.bytes.fetch_add(bytes.len() as u64, Ordering::Relaxed) + bytes.len() as u64;
    if total > MAX_BYTES {
        return;
    }
    p.kept.fetch_add(1, Ordering::Relaxed);
    let job = Job { origin: origin(), found, bytes: bytes.to_vec(), at: p.start.elapsed().as_secs_f32() };
    let _ = p.tx.lock().unwrap_or_else(|e| e.into_inner()).try_send(job);
}

fn safe_name(s: &str) -> String {
    let base = s.rsplit(['\\', '/']).next().unwrap_or(s);
    let mut out: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect();
    out.truncate(48);
    if out.is_empty() { "nofile".into() } else { out }
}

fn write_jobs(dir: PathBuf, rx: Receiver<Job>) {
    let Ok(mut report) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("report.txt")) else { return };
    let _ = writeln!(
        report,
        "# ITZBINAR TEXT PROBE {} - buffers the game read that hold text. Send this folder (zipped).",
        env!("CARGO_PKG_VERSION")
    );
    let mut n = 0u32;
    for job in rx {
        n += 1;
        let f = &job.found;
        let name = format!(
            "{n:04}-{}-{}-{}.bin",
            job.origin.how,
            f.magic.unwrap_or("txt"),
            safe_name(&job.origin.file)
        );
        let saved = std::fs::write(dir.join(&name), &job.bytes).is_ok();
        let head: String = job.bytes.iter().take(16).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        let _ = writeln!(
            report,
            "\n[{n:04}] t={:.0}s {} file={} offset={:#x} address={:#x} size={} saved={} magic={} encoding={} sentences={} utf16={} tokens={} text_bytes={}\n  head: {head}",
            job.at,
            job.origin.how,
            job.origin.file,
            job.origin.offset,
            job.origin.address,
            job.bytes.len(),
            if saved { name.as_str() } else { "no" },
            f.magic.unwrap_or("-"),
            f.encoding(),
            f.sentences,
            f.wide,
            f.tokens,
            f.text_bytes
        );
        for s in &f.samples {
            let _ = writeln!(report, "  | {s}");
        }
        let _ = report.flush();
        if n == 1 || n.is_power_of_two() {
            tracing::info!(kept = n, "ITZBINAR TEXT PROBE: buffers with text kept");
        }
    }
}

/// The folder the probe writes to, if on.
pub fn dir() -> Option<&'static std::path::Path> {
    probe().map(|p| p.dir.as_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_for_people_is_found_and_binary_is_not() {
        let mut gta = vec![0u8; 64];
        gta.extend_from_slice(b"Press ~INPUT_CONTEXT~ to talk to ~b~Lucia~s~.\0Go to the ~y~safehouse~s~.\0Wasted\0");
        gta.extend(std::iter::repeat_n(0x11u8, 400));
        let f = scan(&gta);
        assert!(f.tokens >= 5, "{f:?}");
        assert!(f.is_text(gta.len()));
        assert!(f.samples[0].contains("Press"));

        let mut table = b"2TXG".to_vec();
        table.extend(std::iter::repeat_n(0u8, 300));
        assert_eq!(scan(&table).magic, Some("GXT2"));
        assert!(scan(&table).is_text(table.len()));

        // Shader-ish and binary bytes: no sentences.
        let noise: Vec<u8> = (0..20_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        assert!(!scan(&noise).is_text(noise.len()), "{:?}", scan(&noise));
        let names = b"g_TextureSampler\0VS_Main\0PS_Main\0cbPerFrame\0gViewProj\0".repeat(30);
        assert!(!scan(&names).is_text(names.len()));

        // Many plain sentences, in UTF-16LE too.
        let lines: Vec<u8> = (0..20).flat_map(|i| format!("This is mission line number {i} for you.\0").into_bytes()).collect();
        assert!(scan(&lines).is_text(lines.len()));
        let wide: Vec<u8> = "Welcome back to Leonida, take the car.\0".repeat(20).encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        let w = scan(&wide);
        assert!(w.wide >= 12 && w.is_text(wide.len()), "{w:?}");
        assert_eq!(w.encoding(), "utf16le");
    }

    #[test]
    fn names_are_safe_and_fingerprints_differ() {
        assert_eq!(safe_name("D:\\GTA\\x64\\data\\lang\\american.rpf"), "american.rpf");
        assert_eq!(safe_name(""), "nofile");
        assert_ne!(fingerprint(b"aaaa"), fingerprint(b"aaab"));
    }
}
