//! Ends a hook at `LIMIT` bytes of live heap, with an answer of its own (ADR 5).
//!
//! The limit is reached inside an allocation, possibly with a lock held, so the answer goes to
//! the raw descriptors and the process ends with `_exit`, which runs no exit handlers.
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Display;
use std::fs::File;
use std::io::{Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::SeqCst};
use std::sync::OnceLock;

use crate::call::Call;
use crate::log;
use crate::verdict::Verdict;

pub const RULE: &str = "memory-limit";
const LIMIT: usize = 256 << 20;
const REASON: &str = "Judging this call takes more than the guard's 256 MB. Split the command \
    into smaller ones, or put it in a script file and run that; for a file write or edit, write \
    the file in smaller parts.";

/// Which hook is running, and so what reaching the limit answers.
#[derive(Clone, Copy)]
pub enum Hook {
    PreToolUse = 1,
    PostToolUse = 2,
    SubagentStop = 3,
}

/// No limit: a subcommand without one, or the answer is already decided.
const OFF: u8 = 0;
/// One thread is answering for the limit and will end the process.
const TRIPPED: u8 = u8::MAX;

/// `OFF`, `TRIPPED` or the armed `Hook`. Leaving a `Hook` is what claims the one answer.
static STATE: AtomicU8 = AtomicU8::new(OFF);
static USED: AtomicUsize = AtomicUsize::new(0);
static CALL: OnceLock<log::Context> = OnceLock::new();

pub fn arm(hook: Hook) {
    STATE.store(hook as u8, SeqCst);
}

/// Names the call in the log entry of a refusal that comes later.
pub fn judging(call: &Call) {
    let _ = CALL.set(log::Context::of(call));
}

/// Ends the cap before the hook answers or returns. When another thread is already answering for
/// the limit, this never returns, so a second answer cannot follow.
pub fn settle() {
    if STATE.swap(OFF, SeqCst) == TRIPPED {
        STATE.store(TRIPPED, SeqCst);
        loop {
            std::thread::park();
        }
    }
}

/// Prints the hook's one answer.
pub fn answer(line: impl Display) {
    settle();
    println!("{line}");
}

fn reserve(bytes: usize) {
    if USED.fetch_add(bytes, SeqCst).saturating_add(bytes) > LIMIT {
        trip();
    }
}

fn release(bytes: usize) {
    USED.fetch_sub(bytes, SeqCst);
}

/// Every allocation after the first trip passes, so the answer can be formatted and logged.
fn trip() {
    let hook = match STATE.load(SeqCst) {
        state if state == Hook::PreToolUse as u8 => Hook::PreToolUse,
        state if state == Hook::PostToolUse as u8 => Hook::PostToolUse,
        state if state == Hook::SubagentStop as u8 => Hook::SubagentStop,
        _ => return,
    };
    if STATE
        .compare_exchange(hook as u8, TRIPPED, SeqCst, SeqCst)
        .is_err()
    {
        return;
    }
    // A panic must not unwind out of the allocator.
    let _ = std::panic::catch_unwind(|| stop(hook));
    extern "C" {
        fn _exit(status: std::ffi::c_int) -> !;
    }
    // SAFETY: `_exit` takes any status and touches no memory of this process.
    unsafe { _exit(0) }
}

fn stop(hook: Hook) {
    drain_stdin();
    match hook {
        Hook::PreToolUse => {
            let verdict = Verdict::deny(RULE, REASON).without_user_override();
            let answer = log::record(
                &verdict,
                CALL.get(),
                "(not recorded: over the memory limit)",
            );
            // SAFETY: descriptor 1 is the hook's stdout, and `ManuallyDrop` leaves it open.
            let mut stdout = ManuallyDrop::new(unsafe { File::from_raw_fd(1) });
            let _ = stdout.write_all(format!("{answer}\n").as_bytes());
        }
        Hook::PostToolUse => warn("post-tool-use"),
        Hook::SubagentStop => warn("subagent-stop"),
    }
}

fn warn(hook: &str) {
    log::warn_coded(RULE, &format!("{hook}: stopped at 256 MB, so it allowed"));
}

/// The limit can be reached while the event is still arriving, and leaving it unread breaks the
/// writer's pipe, which loses the answer.
fn drain_stdin() {
    // SAFETY: descriptor 0 is the hook's stdin, and `ManuallyDrop` leaves it open.
    let mut stdin = ManuallyDrop::new(unsafe { File::from_raw_fd(0) });
    let mut buffer = [0; 8192];
    while matches!(stdin.read(&mut buffer), Ok(1..)) {}
}

/// The system allocator, counting the bytes that are live.
struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: every method hands its caller's layout and pointer to `System` unchanged; the counting
// around it never unwinds.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        // SAFETY: the caller upholds `alloc`'s contract.
        let block = unsafe { System.alloc(layout) };
        if block.is_null() {
            release(layout.size());
        }
        block
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        // SAFETY: the caller upholds `alloc_zeroed`'s contract.
        let block = unsafe { System.alloc_zeroed(layout) };
        if block.is_null() {
            release(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `dealloc`'s contract.
        unsafe { System.dealloc(block, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let grown = size.saturating_sub(layout.size());
        if grown > 0 {
            reserve(grown);
        }
        // SAFETY: the caller upholds `realloc`'s contract.
        let moved = unsafe { System.realloc(block, layout, size) };
        if moved.is_null() {
            release(grown);
        } else {
            release(layout.size().saturating_sub(size));
        }
        moved
    }
}

/// The limit ends the process, so each case runs in a copy of this test binary.
#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const CHILD: &str = "AGENT_GUARD_CAP_CHILD";

    fn over_the_limit() {
        std::hint::black_box(Vec::<u8>::with_capacity(LIMIT));
    }

    /// The stdout of `test` run alone as a child, which must end by itself.
    fn child(test: &str) -> String {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("{test} hung");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", out.status);
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn a_trip_answers_while_another_thread_holds_stdout() {
        if std::env::var_os(CHILD).is_none() {
            let out = child("cap::tests::a_trip_answers_while_another_thread_holds_stdout");
            assert_eq!(out.matches(r#""permissionDecision":"deny""#).count(), 1);
            return;
        }
        let _held = std::io::stdout().lock();
        arm(Hook::PreToolUse);
        let _ = std::thread::spawn(over_the_limit).join();
        unreachable!("the trip ends the process");
    }

    #[test]
    fn nothing_is_added_to_an_answer_already_given() {
        if std::env::var_os(CHILD).is_none() {
            let out = child("cap::tests::nothing_is_added_to_an_answer_already_given");
            assert!(out.contains("the answer"), "{out}");
            assert!(!out.contains(RULE), "{out}");
            return;
        }
        arm(Hook::PreToolUse);
        answer("the answer");
        over_the_limit();
    }
}
