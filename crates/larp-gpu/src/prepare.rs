//! Offline shader preparation for `KRD.exe prepare-shaders` (ITZBINAR; the idea is VODKA's by
//! skuza, skuza-oss/vodka, GPL-3.0-or-later). Kept out of `shader_cache.rs` on purpose: that
//! file is part of every translation's cache key, and changing it would make every cached
//! translation stale.

/// Makes the host device as a run does, so the view heap limit and the wave width that enter
/// every cache key are this card's. `false` without a device: the keys would then not be the
/// ones a run looks up, and nothing should be prepared.
pub fn prepare_host_for_cache() -> bool {
    crate::descriptor::host::probe_view_limit();
    crate::host::host().is_some()
}

/// Translates `container` through the disk cache with the key a run uses, so the run finds it
/// there instead of translating it while the game waits.
pub fn warm_container(container: &[u8]) -> Result<(), String> {
    crate::shader_cache::host_shader(container).map(|_| ())
}

/// Shaders found in the cache and translated since the start.
pub fn stats() -> (u64, u64) {
    crate::shader_cache::counts()
}
