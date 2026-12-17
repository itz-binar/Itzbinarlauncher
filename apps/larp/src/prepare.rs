//! `KRD.exe prepare-shaders`: translate every shader of the game into the run's own shader cache
//! before play, so a run finds each translation there instead of making it while the game waits
//! (the stutter of a first visit). ITZBINAR's launcher runs it once before the first PLAY and
//! after a KRD update.
//!
//! The idea and the cache-key rules follow VODKA's `prepare-shaders` by skuza
//! (skuza-oss/vodka, GPL-3.0-or-later); the code here is KRD's own, on KRD's cache.
//!
//! Only the translations are prepared. A pipeline needs the draw's state (targets, blend, the
//! vertex layout), which only the game gives: KRD makes those in play, keeps them in
//! `<cache>/pipelines` and loads them at each start, as before.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::shader::{MAX_FILE, sources};

pub fn prepare_shaders(paths: Vec<PathBuf>, jobs: Option<usize>) -> Result<()> {
    let paths = crate::default_paths(paths)?;
    let cfg = larp_core::Config::load()?;
    let shaders = cfg.cache_subdir("shaders")?;
    // The same folders and the same order as `run`: the cache first, then our replacements
    // (the view heap limit, part of every key, depends on them).
    larp_hle::modules::d3d12x::use_shader_cache(shaders.clone(), cfg.cache_subdir("pipelines")?);
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    if !larp_gpu::prepare::prepare_host_for_cache() {
        bail!("no D3D12 device on this PC: the shaders cannot be prepared for its card");
    }
    println!("ITZBINAR PREPARE-SHADERS 1");
    println!("cache_dir    {}", shaders.display());

    // Translation is CPU work: every logical core but one, so the PC stays usable.
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = jobs.unwrap_or(logical.saturating_sub(1)).clamp(1, 64);
    println!("workers      {threads}");

    let seen = Mutex::new(HashSet::new());
    let done = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let found = AtomicUsize::new(0);
    let start = Instant::now();
    let mut last = Instant::now();
    for root in &paths {
        for entry in walkdir::WalkDir::new(root)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() || entry.metadata().map_or(0, |m| m.len()) > MAX_FILE {
                continue;
            }
            let Ok(data) = std::fs::read(entry.path()) else {
                continue;
            };
            let jobs = sources(&data);
            if jobs.is_empty() {
                continue;
            }
            println!(
                "archive      {} ({} records)",
                entry.path().display(),
                jobs.len()
            );
            let next = AtomicUsize::new(0);
            std::thread::scope(|s| {
                for _ in 0..threads.min(jobs.len()) {
                    s.spawn(|| {
                        while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let Some(bytes) = job.bytes() else { continue };
                            // The cache key is the whole container: one translation each.
                            if !seen
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(blake3::hash(&bytes))
                            {
                                continue;
                            }
                            found.fetch_add(1, Ordering::Relaxed);
                            match larp_gpu::prepare::warm_container(&bytes) {
                                Ok(()) => done.fetch_add(1, Ordering::Relaxed),
                                Err(_) => failed.fetch_add(1, Ordering::Relaxed),
                            };
                        }
                    });
                }
                // Progress about once a second, for the launcher's bar.
                while next.load(Ordering::Relaxed) < jobs.len() {
                    std::thread::sleep(Duration::from_millis(200));
                    if last.elapsed() >= Duration::from_secs(1) {
                        last = Instant::now();
                        progress(&done, &failed, &found);
                    }
                }
            });
        }
    }
    progress(&done, &failed, &found);
    let (hits, misses) = larp_gpu::prepare::stats();
    println!(
        "prepared     {}/{} shaders ({hits} were cached, {misses} newly translated, {} do not translate) in {} s",
        done.load(Ordering::Relaxed),
        found.load(Ordering::Relaxed),
        failed.load(Ordering::Relaxed),
        start.elapsed().as_secs()
    );
    Ok(())
}

fn progress(done: &AtomicUsize, failed: &AtomicUsize, found: &AtomicUsize) {
    use std::io::Write;
    let (d, f, n) = (
        done.load(Ordering::Relaxed),
        failed.load(Ordering::Relaxed),
        found.load(Ordering::Relaxed),
    );
    println!("progress     {}/{} ({} do not translate)", d + f, n, f);
    let _ = std::io::stdout().flush();
}
