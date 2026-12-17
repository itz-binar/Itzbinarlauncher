//! ITZBINAR FORESIGHT: the pipelines a draw is about to ask for, made
//! before it asks.
//!
//! A place seen for the first time asks for tens of pipelines within a few
//! frames, and each one a draw finds unmade is made by the title's thread
//! that waits for it, one after the other, while the workers have nothing
//! to do: the world's first second made 139 that way in one run, a 1.6 s
//! frame ([`super::created`]). FORESIGHT starts the ones likely to come next
//! as soon as the first of them is asked for, on the workers, side by side,
//! so the draws that follow find them made or nearly:
//!
//! - learned: which pipelines earlier runs asked for within [`WINDOW`]
//!   after each one ([`Session`]), kept in [`FILE`] beside the blobs; each
//!   run's links count [`DECAY`] as much in the next, and a link is trusted
//!   from [`TRUST`] (seen in the last run, or in two before it);
//! - siblings, where nothing is learned for it yet: the ones the title
//!   created just before and after it, in the same moment (an asset's
//!   materials are created together).
//!
//! The same pipelines, made the same way, only sooner: nothing is drawn
//! otherwise, no draw waits more, nothing is skipped. They are queued
//! behind every draw's ask and ahead of the background, below normal
//! priority, only while the card has room under the evictor's limit (and
//! not while the video memory is tight or Windows' commit is low); they are
//! kept resident like a drawn one, and the evictor gives back first those
//! no draw asked for. They do not count in the queue's progress bar.
//! `LARP_FORESIGHT=1` (off unless set).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Pending;

/// The learned links, beside the blobs.
const FILE: &str = "foresight.txt";
/// A pipeline asked for within this long after another follows it.
const WINDOW: Duration = Duration::from_millis(1_500);
/// Each ask links to at most this many asked just before it.
const LINKS_BACK: usize = 16;
/// Followers kept for each pipeline in the file, and started for one ask.
const FOLLOWERS_KEPT: usize = 24;
const FOLLOWERS_USED: usize = 24;
/// An earlier run's link counts this much in the next.
const DECAY: f32 = 0.7;
/// A link is followed from this score, and kept in the file from [`FLOOR`].
const TRUST: f32 = 0.9;
const FLOOR: f32 = 0.25;
/// The file keeps the links of at most this many pipelines.
const MODEL_KEYS: usize = 40_000;
/// Siblings: created this many before and after, within this many ms.
const SIBLINGS_BEFORE: usize = 3;
const SIBLINGS_AFTER: usize = 8;
const SIBLING_MS: u64 = 2_000;
/// At most this many started and not taken by a worker yet.
const IN_FLIGHT_MAX: u64 = 96;
/// Started only while the resident ones, with those in flight, stay under
/// this share of the evictor's limit; and while the card's memory is used
/// below [`CARD_TIGHT_PERCENT`].
const ROOM_PERCENT: u64 = 92;
const CARD_TIGHT_PERCENT: u64 = 92;

static STARTED: AtomicU64 = AtomicU64::new(0);
static READY: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static UNUSED: AtomicU64 = AtomicU64::new(0);
static IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
static CARD_TIGHT: AtomicBool = AtomicBool::new(false);

/// Whether FORESIGHT is on (`LARP_FORESIGHT=1`).
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var("LARP_FORESIGHT").as_deref().map(str::trim), Ok("1" | "on" | "true"));
        // (What earlier runs learned is read at the first ask in play, once
        // the cache's folder is surely known: the title creates its first
        // pipelines, which call this, very early.)
        if on {
            tracing::info!(
                "pipelines: ITZBINAR FORESIGHT: the pipelines likely to be asked for next are made ahead, on the workers"
            );
        }
        on
    })
}

/// For the performance panel: those made in time for their first draw,
/// those still being made at it, and those started.
pub(super) fn counts() -> Option<[u64; 3]> {
    on().then(|| [READY.load(Ordering::Relaxed), LATE.load(Ordering::Relaxed), STARTED.load(Ordering::Relaxed)])
}

/// One taken by a worker or a title thread, or asked for by a draw, before
/// it was made.
pub(super) fn in_flight_done() {
    let _ = IN_FLIGHT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_sub(1)));
}

/// The first draw of one it started: made in time or not.
pub(super) fn asked_predicted(made: bool) {
    (if made { &READY } else { &LATE }).fetch_add(1, Ordering::Relaxed);
}

/// One it started that the evictor gave back before any draw asked for it.
pub(super) fn unused() {
    UNUSED.fetch_add(1, Ordering::Relaxed);
}

// ------------------------------------------------------------------ the learned links

/// Each pipeline's followers, by key, the strongest first.
#[derive(Default)]
pub(super) struct Model {
    ids: HashMap<Arc<str>, u32>,
    keys: Vec<Arc<str>>,
    next: Vec<Vec<(u32, f32)>>,
}

impl Model {
    fn id(&mut self, key: &str) -> u32 {
        if let Some(&i) = self.ids.get(key) {
            return i;
        }
        let i = self.keys.len() as u32;
        let key: Arc<str> = Arc::from(key);
        self.ids.insert(key.clone(), i);
        self.keys.push(key);
        self.next.push(Vec::new());
        i
    }

    /// The file's text: `K <key>` lines, numbered from 0 in order, and
    /// `E <from> <to> <score>` lines by those numbers. Anything else, and a
    /// link to a number not given, is skipped.
    pub(super) fn parse(text: &str) -> Model {
        let mut m = Model::default();
        let mut numbered: Vec<u32> = Vec::new();
        for line in text.lines() {
            let mut parts = line.split_ascii_whitespace();
            match parts.next() {
                Some("K") => {
                    if let Some(k) = parts.next() {
                        let id = m.id(k);
                        numbered.push(id);
                    }
                }
                Some("E") => {
                    let (Some(a), Some(b), Some(s)) = (parts.next(), parts.next(), parts.next()) else { continue };
                    let (Ok(a), Ok(b), Ok(s)) = (a.parse::<usize>(), b.parse::<usize>(), s.parse::<f32>()) else {
                        continue;
                    };
                    let (Some(&a), Some(&b)) = (numbered.get(a), numbered.get(b)) else { continue };
                    if a != b && s.is_finite() && s > 0.0 {
                        m.next[a as usize].push((b, s));
                    }
                }
                _ => {}
            }
        }
        for list in &mut m.next {
            list.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
        }
        m
    }

    /// The trusted followers of `key`, the strongest first.
    pub(super) fn followers(&self, key: &str) -> Vec<&str> {
        let Some(&i) = self.ids.get(key) else { return Vec::new() };
        self.next[i as usize]
            .iter()
            .filter(|(_, s)| *s >= TRUST)
            .take(FOLLOWERS_USED)
            .map(|(j, _)| &*self.keys[*j as usize])
            .collect()
    }

    pub(super) fn len(&self) -> usize {
        self.keys.len()
    }
}

/// This run's asks: each linked to those asked within [`WINDOW`] before it.
#[derive(Default)]
pub(super) struct Session {
    recent: VecDeque<(u32, Instant)>,
    ids: HashMap<Arc<str>, u32>,
    keys: Vec<Arc<str>>,
    pairs: HashSet<(u32, u32)>,
    pub(super) seen: u64,
}

impl Session {
    pub(super) fn see(&mut self, key: &str, at: Instant) {
        let id = match self.ids.get(key) {
            Some(&i) => i,
            None => {
                let i = self.keys.len() as u32;
                let key: Arc<str> = Arc::from(key);
                self.ids.insert(key.clone(), i);
                self.keys.push(key);
                i
            }
        };
        while let Some(&(_, t)) = self.recent.front() {
            if at.saturating_duration_since(t) > WINDOW {
                self.recent.pop_front();
            } else {
                break;
            }
        }
        for &(q, _) in self.recent.iter().rev().take(LINKS_BACK) {
            if q != id {
                self.pairs.insert((q, id));
            }
        }
        self.recent.push_back((id, at));
        if self.recent.len() > LINKS_BACK * 4 {
            self.recent.pop_front();
        }
        self.seen += 1;
    }
}

/// The file's text for `earlier`'s links, each [`DECAY`] as strong, with
/// this run's added (1 each): per pipeline the [`FOLLOWERS_KEPT`] strongest
/// from [`FLOOR`], for the [`MODEL_KEYS`] pipelines with the most.
pub(super) fn merged(earlier: &Model, session: &Session) -> String {
    let mut by_from: HashMap<&str, HashMap<&str, f32>> = HashMap::new();
    for (i, list) in earlier.next.iter().enumerate() {
        let from = &*earlier.keys[i];
        for &(j, s) in list {
            *by_from.entry(from).or_default().entry(&*earlier.keys[j as usize]).or_insert(0.0) += s * DECAY;
        }
    }
    for &(a, b) in &session.pairs {
        *by_from
            .entry(&*session.keys[a as usize])
            .or_default()
            .entry(&*session.keys[b as usize])
            .or_insert(0.0) += 1.0;
    }
    let mut froms: Vec<(&str, Vec<(&str, f32)>, f32)> = by_from
        .into_iter()
        .filter_map(|(from, to)| {
            let mut v: Vec<(&str, f32)> = to.into_iter().filter(|(_, s)| *s >= FLOOR).collect();
            if v.is_empty() {
                return None;
            }
            v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            v.truncate(FOLLOWERS_KEPT);
            let total = v.iter().map(|x| x.1).sum::<f32>();
            Some((from, v, total))
        })
        .collect();
    froms.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    froms.truncate(MODEL_KEYS);
    let mut number: HashMap<&str, usize> = HashMap::new();
    let mut keys: Vec<&str> = Vec::new();
    for (from, to, _) in &froms {
        for k in std::iter::once(*from).chain(to.iter().map(|x| x.0)) {
            if !number.contains_key(k) {
                number.insert(k, keys.len());
                keys.push(k);
            }
        }
    }
    let mut text = String::with_capacity(keys.len() * 36 + froms.len() * 200);
    text.push_str("# ITZBINAR FORESIGHT 1: which pipelines followed which (K: key, E: from to score)\n");
    for k in &keys {
        text.push_str("K ");
        text.push_str(k);
        text.push('\n');
    }
    for (from, to, _) in &froms {
        let a = number[from];
        for (k, s) in to {
            text.push_str(&format!("E {a} {} {s:.2}\n", number[k]));
        }
    }
    text
}

/// The indices of the siblings of the one created `at`-th, of `len`.
pub(super) fn sibling_range(at: usize, len: usize) -> std::ops::Range<usize> {
    at.saturating_sub(SIBLINGS_BEFORE)..at.saturating_add(SIBLINGS_AFTER + 1).min(len)
}

/// The links as the run found them (read once).
fn earlier() -> &'static Model {
    static EARLIER: OnceLock<Model> = OnceLock::new();
    EARLIER.get_or_init(|| {
        super::super::blobs::dir()
            .and_then(|d| std::fs::read_to_string(d.join(FILE)).ok())
            .map(|t| Model::parse(&t))
            .unwrap_or_default()
    })
}

// ------------------------------------------------------------------ in the run

/// Every pipeline the title created, in order, with when (ms).
static BORN: Mutex<Vec<(u64, Arc<Pending>)>> = Mutex::new(Vec::new());

/// The title created `p` (or created it again: the first time counts).
pub(super) fn born(p: &Arc<Pending>) {
    if !on() || p.computes() {
        return;
    }
    let mut born = BORN.lock().unwrap_or_else(|e| e.into_inner());
    if p.born.load(Ordering::Relaxed) != u64::MAX {
        return;
    }
    p.born.store(born.len() as u64, Ordering::Relaxed);
    born.push((crate::host::now_ms(), p.clone()));
}

/// Asks waiting for the learner.
static ASKS: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

/// Whether there is room for more: under the evictor's limit (or with every
/// pipeline kept, a raised heap), the card's memory not tight, Windows'
/// commit not low, and not too many in flight.
fn room() -> bool {
    if super::DRAWN_COMMIT_LOW.load(Ordering::Relaxed)
        || CARD_TIGHT.load(Ordering::Relaxed)
        || IN_FLIGHT.load(Ordering::Relaxed) >= IN_FLIGHT_MAX
    {
        return false;
    }
    let limit = super::LIMIT_NOW.load(Ordering::Relaxed);
    if limit == 0 {
        return super::keep_graphics_pipelines() || super::keep_drawn_pipelines_enabled();
    }
    let resident = super::KEPT_FOR_DRAWS.load(Ordering::Relaxed);
    resident + IN_FLIGHT.load(Ordering::Relaxed) < limit * ROOM_PERCENT / 100
}

/// A draw asked for `p`, for the first time in this run or again after it
/// was given back: noted for the learning, and those likely to be asked
/// for next started on the workers.
pub(super) fn foresee(p: &Arc<Pending>) {
    if !on() || p.computes() || p.base.is_some() || super::holding_input() {
        return;
    }
    ASKS.lock().unwrap_or_else(|e| e.into_inner()).push((p.key.clone(), Instant::now()));
    start_learner();
    if !room() || super::WORKERS.load(Ordering::Relaxed) == 0 {
        return;
    }
    let learned = earlier().followers(&p.key);
    let picks: Vec<Arc<Pending>> = if !learned.is_empty() {
        let shared = super::SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(map) = shared.as_ref() else { return };
        learned.iter().filter_map(|k| map.get(*k).cloned()).collect()
    } else {
        let at = p.born.load(Ordering::Relaxed);
        if at == u64::MAX {
            return;
        }
        let at = at as usize;
        let born = BORN.lock().unwrap_or_else(|e| e.into_inner());
        let Some(&(ms, _)) = born.get(at) else { return };
        sibling_range(at, born.len())
            .filter(|&i| i != at)
            .filter_map(|i| born.get(i))
            .filter(|(m, _)| m.abs_diff(ms) <= SIBLING_MS)
            .map(|(_, q)| q.clone())
            .collect()
    };
    let frame = crate::frame::current();
    let mut started = 0u64;
    for q in picks {
        if IN_FLIGHT.load(Ordering::Relaxed) >= IN_FLIGHT_MAX {
            break;
        }
        if q.computes()
            || q.base.is_some()
            || q.shaders.is_empty()
            || q.made.get().is_some()
            || super::super::skipped_shader(&q.shaders).is_some()
        {
            continue;
        }
        if super::predict(&q, frame) {
            IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
            started += 1;
        }
    }
    if started > 0 {
        STARTED.fetch_add(started, Ordering::Relaxed);
    }
}

/// The learner: takes the asks every two seconds, writes the links once a
/// minute when there are new ones, says how it went, and watches the
/// card's memory for [`room`].
fn start_learner() {
    static STARTED_ONCE: OnceLock<()> = OnceLock::new();
    if STARTED_ONCE.get().is_some() {
        return;
    }
    STARTED_ONCE.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("larp-foresight".into()).spawn(|| {
            let mut session = Session::default();
            let mut written = 0u64;
            let mut passes = 0u64;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                passes += 1;
                let tight = crate::cardmem::figures()
                    .filter(|f| f.budget > 0)
                    .is_some_and(|f| f.used.saturating_mul(100) / f.budget >= CARD_TIGHT_PERCENT);
                CARD_TIGHT.store(tight, Ordering::Relaxed);
                let asks = std::mem::take(&mut *ASKS.lock().unwrap_or_else(|e| e.into_inner()));
                for (key, at) in &asks {
                    session.see(key, *at);
                }
                if passes % 30 == 0 {
                    tracing::info!(
                        started = STARTED.load(Ordering::Relaxed),
                        ready_in_time = READY.load(Ordering::Relaxed),
                        late = LATE.load(Ordering::Relaxed),
                        given_back_unused = UNUSED.load(Ordering::Relaxed),
                        asks_this_run = session.seen,
                        links_this_run = session.pairs.len(),
                        learned_before = earlier().len(),
                        card_tight = tight,
                        "pipelines: ITZBINAR FORESIGHT"
                    );
                    if session.seen != written {
                        written = session.seen;
                        write(&session);
                    }
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "pipelines: ITZBINAR FORESIGHT's learner did not start");
        }
    });
}

fn write(session: &Session) {
    let Some(dir) = super::super::blobs::dir() else { return };
    let text = merged(earlier(), session);
    let tmp = dir.join(format!("{FILE}.tmp"));
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, dir.join(FILE)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u32) -> String {
        format!("{n:032x}")
    }

    #[test]
    fn foresight_learns_who_follows_within_the_window() {
        let t0 = Instant::now();
        let mut s = Session::default();
        s.see(&key(1), t0);
        s.see(&key(2), t0 + Duration::from_millis(100));
        s.see(&key(3), t0 + Duration::from_millis(900));
        // Past the window from 1 and 2: linked to nothing before it but 3.
        s.see(&key(4), t0 + Duration::from_millis(2_300));
        // Asked again: no link to itself.
        s.see(&key(4), t0 + Duration::from_millis(2_350));
        let pairs: HashSet<(String, String)> = s
            .pairs
            .iter()
            .map(|&(a, b)| (s.keys[a as usize].to_string(), s.keys[b as usize].to_string()))
            .collect();
        let want: HashSet<(String, String)> =
            [(1, 2), (1, 3), (2, 3), (3, 4)].iter().map(|&(a, b)| (key(a), key(b))).collect();
        assert_eq!(pairs, want);
        assert_eq!(s.seen, 5);
    }

    #[test]
    fn foresight_file_round_trips_decays_and_trusts() {
        let t0 = Instant::now();
        let mut s = Session::default();
        s.see(&key(1), t0);
        s.see(&key(2), t0 + Duration::from_millis(10));
        s.see(&key(3), t0 + Duration::from_millis(20));
        let first = Model::parse(&merged(&Model::default(), &s));
        assert_eq!(first.followers(&key(1)), [key(2).as_str(), key(3).as_str()]);
        assert_eq!(first.followers(&key(3)), Vec::<&str>::new());
        // A run without them: 0.7, kept but not trusted; seen again: trusted.
        let second = Model::parse(&merged(&first, &Session::default()));
        assert!(second.followers(&key(1)).is_empty());
        assert_eq!(second.len(), 3);
        let mut again = Session::default();
        again.see(&key(1), t0);
        again.see(&key(3), t0 + Duration::from_millis(5));
        let third = Model::parse(&merged(&second, &again));
        // 1 -> 3: 0.7 * 0.7 + 1 = 1.49, ahead of 1 -> 2: 0.49 (kept, not trusted).
        assert_eq!(third.followers(&key(1)), [key(3).as_str()]);
        // Faded below the floor after enough runs without.
        let mut m = third;
        for _ in 0..6 {
            m = Model::parse(&merged(&m, &Session::default()));
        }
        assert_eq!(m.len(), 0);
        // Damaged lines are skipped.
        let bad = Model::parse("K aa\nK bb\nE 0 1 2.0\nE 0 9 5\nE x 1 1\nE 1 1 3\nE 1 0 nan\nZ\n");
        assert_eq!(bad.followers("aa"), ["bb"]);
        assert!(bad.followers("bb").is_empty());
    }

    #[test]
    fn foresight_siblings_stay_inside_the_list() {
        assert_eq!(sibling_range(0, 5), 0..5);
        assert_eq!(sibling_range(10, 100), 7..19);
        assert_eq!(sibling_range(98, 100), 95..100);
    }
}
