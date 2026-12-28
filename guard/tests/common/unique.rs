use std::sync::atomic::{AtomicUsize, Ordering};

/// A name suffix no other test has: tests share a process, and runs can overlap.
pub fn unique() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
