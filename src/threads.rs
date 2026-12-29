//! Work shared out over the processor.

use std::sync::atomic::{AtomicUsize, Ordering};

pub fn all() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Enough to be quick, leaving a little of the machine for its owner.
pub fn spare() -> usize {
    all().saturating_sub(2).max(1)
}

/// From now on this thread only gets what nobody else on the computer wants.
pub fn give_way() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut core::ffi::c_void;
            fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
        }
        const IDLE: i32 = -15;
        // SAFETY: the first gives a stand-in for the thread that asks, which is always good for the second.
        if unsafe { SetThreadPriority(GetCurrentThread(), IDLE) } == 0 {
            log::warn!("a thread could not be made to give way");
        }
    }
}

/// Runs `job` for every item, keeping the order of the results.
pub fn parallel<T: Sync, R: Send>(items: &[T], threads: usize, job: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { return mine };
                mine.push((i, job(i, item)));
            }
        };
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        workers.into_iter().flat_map(|w| w.join().expect("a worker should not panic")).collect()
    });
    out.sort_by_key(|r| r.0);
    out.into_iter().map(|r| r.1).collect()
}
