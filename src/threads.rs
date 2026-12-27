//! Work shared out over the processor.

use std::sync::atomic::{AtomicUsize, Ordering};

pub fn all() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Enough to be quick, leaving a little of the machine for its owner.
pub fn spare() -> usize {
    all().saturating_sub(2).max(1)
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
