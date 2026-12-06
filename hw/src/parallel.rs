// SPDX-License-Identifier: MIT
//! Work spread over the machine's cores: the VIP's pictures and their colours, jobs that do not
//! depend on each other and whose results are put together in order (so the result is the same
//! whatever the number of threads). The threads are a pool started once (starting threads every
//! frame costs more than the work saves, on the Switch most). Sequential in the browser (one
//! thread there) and with one core; `RC_THREADS=N` sets how many (measuring).

use std::sync::OnceLock;

/// Called first in each of the pool's threads with its number (0, 1, …): where the system does
/// not spread threads over its cores by itself (the Switch puts every thread on the program's
/// core), a platform pins them ([`set_pin`]).
static PIN: OnceLock<fn(usize)> = OnceLock::new();

/// Sets how the pool's threads are put on their cores (at the start, before any work).
pub fn set_pin(pin: fn(usize)) {
    let _ = PIN.set(pin);
}

/// How many threads share the work (set by [`set_threads`], else `RC_THREADS`, else one per
/// core, three at most).
static N: OnceLock<usize> = OnceLock::new();

/// Sets how many threads share the work (at the start, before any work).
pub fn set_threads(n: usize) {
    let _ = N.set(n.max(1));
}

/// How many threads share the work.
pub fn threads() -> usize {
    if cfg!(target_family = "wasm") {
        return 1;
    }
    *N.get_or_init(|| {
        std::env::var("RC_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|n| n.get().min(3))
                    .unwrap_or(1)
            })
            .max(1)
    })
}

/// The pool (none: one thread, or it could not start).
fn pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = threads();
        if n <= 1 {
            return None;
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .stack_size(512 << 10)
            .thread_name(|i| format!("parallel {i}"))
            .start_handler(|i| {
                if let Some(pin) = PIN.get() {
                    pin(i);
                }
            })
            .build()
            .ok()
    })
    .as_ref()
}

/// `f` on every item, each result at its item's place.
pub fn map<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync + Send) -> Vec<R> {
    use rayon::prelude::*;
    match pool() {
        Some(pool) if items.len() > 1 => {
            pool.install(|| items.into_par_iter().with_max_len(1).map(f).collect())
        }
        _ => items.into_iter().map(f).collect(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn in_order() {
        let v: Vec<usize> = (0..100).collect();
        assert_eq!(
            super::map(v.clone(), |x| x * 2),
            v.iter().map(|x| x * 2).collect::<Vec<_>>()
        );
    }
}
