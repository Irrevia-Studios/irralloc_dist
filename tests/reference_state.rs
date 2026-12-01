mod geometry {
    pub const ARENAS: usize = 4;
}
mod config {
    pub const WARNINGS_ARE_ERRORS: bool = false;
}
#[path = "../src/futex.rs"]
mod futex;
#[path = "../src/references.rs"]
mod references;
mod os {
    unsafe extern "C" {
        fn __errno_location() -> *mut i32;
        pub fn syscall(number: i64, ...) -> i64;
    }
    pub fn errno() -> i32 {
        // SAFETY: libc returns this thread's live, aligned errno cell.
        unsafe { *__errno_location() }
    }
    pub fn set_errno(value: i32) {
        // SAFETY: this thread exclusively owns its live errno cell.
        unsafe {
            *__errno_location() = value;
        }
    }
    pub fn fatal(message: &str) -> ! {
        eprintln!("{message}");
        std::process::abort()
    }
    pub fn diagnostic(bytes: &[u8]) {
        eprint!("{}", String::from_utf8_lossy(bytes));
    }
}
use references::{References, ResizeScope};
fn fork_drain() {
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    };
    let admitted = Arc::new(Barrier::new(geometry::ARENAS + 1));
    let release = Arc::new(Barrier::new(geometry::ARENAS + 1));
    let mut workers = Vec::new();
    for arena in 0..geometry::ARENAS {
        let admitted = admitted.clone();
        let release = release.clone();
        workers.push(std::thread::spawn(move || {
            let _scope = ResizeScope::try_enter(arena).unwrap();
            admitted.wait();
            release.wait();
        }));
    }
    admitted.wait();
    let drained = Arc::new(AtomicBool::new(false));
    let complete = drained.clone();
    let fork = std::thread::spawn(move || {
        references::before_fork();
        complete.store(true, Ordering::SeqCst);
    });
    while ResizeScope::try_enter(0).is_some() {
        std::thread::yield_now();
    }
    assert!(!drained.load(Ordering::SeqCst));
    assert!(ResizeScope::try_enter(geometry::ARENAS - 1).is_none());
    release.wait();
    for worker in workers {
        worker.join().unwrap();
    }
    fork.join().unwrap();
    assert!(drained.load(Ordering::SeqCst));
    references::after_fork();
    assert!(ResizeScope::try_enter(0).is_some());
}
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut refs = References::ZERO;
    match mode.as_str() {
        "overflow" => References::from_bits((1 << 28) - 1).increment(),
        "underflow" => {
            refs.decrement();
        }
        "double-owner" => {
            refs.increment();
            refs.retire();
            refs.retire();
        }
        "busy-owner" => {
            refs.begin_resize();
            refs.retire();
        }
        "finish-idle" => refs.end_resize(),
        "retired-zero" => References::from_bits(1 << 31).increment(),
        _ => {
            let mut compiler = References::initial(true);
            assert!(compiler.compiler_managed());
            assert_eq!(compiler.count(), 1);
            assert!(!compiler.has_extra());
            compiler.increment();
            assert!(compiler.has_extra());
            assert!(compiler.retire());
            assert!(!compiler.retired());
            assert!(compiler.decrement());
            let mut cleared = References::ZERO;
            cleared.increment();
            assert!(cleared.retire());
            cleared.mark_cleared();
            assert!(cleared.cleared());
            assert!(cleared.decrement());
            refs.check_owned();
            assert_eq!(refs.count(), 0);
            assert!(!refs.has_extra());
            assert!(!refs.retire());
            refs.increment();
            refs.increment();
            assert!(refs.has_extra());
            assert_eq!(refs.count(), 2);
            assert!(!refs.decrement());
            refs.begin_resize();
            refs.increment();
            assert!(!refs.decrement());
            refs.end_resize();
            assert!(refs.retire());
            assert_eq!(refs.count(), 1);
            assert!(refs.decrement());
            assert_eq!(refs.count(), 0);
            assert_eq!(References::from_bits(refs.bits()).bits(), refs.bits());
            {
                let _a = ResizeScope::try_enter(0).unwrap();
                let _b = ResizeScope::try_enter(0).unwrap();
            }
            references::before_fork();
            references::after_fork();
            references::before_fork();
            references::child_fork();
            {
                let _a = ResizeScope::try_enter(0).unwrap();
            }
            fork_drain();
        }
    }
}
