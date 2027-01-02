//! The threads of inference.
//!
//! On Apple silicon RTen uses the performance cores alone. The efficiency cores
//! make pages noticeably faster, so a larger pool is made there.

use std::sync::Arc;

use rten::{RunOptions, ThreadPool};

/// The pool of all inference. Work outside it would nest one pool in another.
pub(crate) fn pool() -> &'static ThreadPool {
    match larger() {
        Some(pool) => pool,
        None => rten::thread_pool(),
    }
}

/// Options that run a model in [`pool`].
pub(crate) fn run_options() -> Option<RunOptions> {
    larger().map(|pool| RunOptions::default().with_thread_pool(Some(pool.clone())))
}

/// `None` where the pool of RTen is the one to use.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn larger() -> Option<&'static Arc<ThreadPool>> {
    use rten_simd::isa_detection::macos::sysctl_int;
    static POOL: std::sync::OnceLock<Option<Arc<ThreadPool>>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        // A number that was asked for is left to RTen.
        if std::env::var_os("RTEN_NUM_THREADS")
            .is_some_and(|n| n.to_string_lossy().parse::<u32>().is_ok())
        {
            return None;
        }
        let cores = |name| sysctl_int(name).ok().and_then(|n| usize::try_from(n).ok());
        let performance = cores(c"hw.perflevel0.physicalcpu")?;
        let efficiency = cores(c"hw.perflevel1.physicalcpu").unwrap_or(0);
        let threads = threads(performance, efficiency, cores(c"hw.physicalcpu")?);
        (threads > performance).then(|| Arc::new(ThreadPool::with_num_threads(threads)))
    })
    .as_ref()
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn larger() -> Option<&'static Arc<ThreadPool>> {
    None
}

/// As many efficiency cores as performance cores at most, and one core left
/// free if that still uses every performance core.
#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn threads(performance: usize, efficiency: usize, physical: usize) -> usize {
    (performance + efficiency.min(performance)).min(physical.saturating_sub(1).max(performance))
}

#[cfg(test)]
mod tests {
    use super::threads;

    #[test]
    fn efficiency_cores_are_added() {
        assert_eq!(threads(4, 6, 10), 8);
        assert_eq!(threads(4, 4, 8), 7);
        assert_eq!(threads(8, 0, 8), 8);
    }
}
