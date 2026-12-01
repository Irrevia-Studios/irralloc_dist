//! Fork-aware gates for initialization before atfork registration.
use crate::{
    lock::{Guard, Mutex},
    os,
};
use core::sync::atomic::{AtomicU32, Ordering};

/// Bootstrap gates can be inherited before atfork handlers have been installed.
/// A new process claims recovery before resetting a gate, so threads in that
/// child cannot enter initialization while another thread is recovering it.
pub struct InitLock {
    gate: Mutex<()>,
    process: AtomicU32,
}
impl InitLock {
    pub const fn new() -> Self {
        Self {
            gate: Mutex::new(()),
            process: AtomicU32::new(0),
        }
    }
    pub fn lock(&self, recover: impl FnOnce()) -> Guard<'_, ()> {
        const RECOVERING: u32 = 1 << 31;
        let process = os::process_id();
        loop {
            let old = self.process.load(Ordering::Acquire);
            if old == process {
                break;
            }
            if old == process | RECOVERING {
                core::hint::spin_loop();
                continue;
            }
            if self
                .process
                .compare_exchange(
                    old,
                    process | RECOVERING,
                    Ordering::Acquire,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                if old != 0 {
                    // The gate/value live in private memory. Only this process
                    // claimant can touch them until the Release below.
                    // SAFETY: Only this fork child recovery claimant can reset the inherited
                    // private gate before publishing its PID; other child threads wait
                    // for that publication.
                    unsafe { self.gate.reset() };
                    recover();
                }
                self.process.store(process, Ordering::Release);
                break;
            }
        }
        self.gate.lock()
    }
    #[allow(
        clippy::mem_forget,
        reason = "Atfork holds the gate across C callback boundaries; parent/child handlers explicitly release/reset it."
    )]
    /// Hold this bootstrap gate across fork callback boundaries.
    ///
    /// # Safety
    /// Call only from a fork prepare handler after initialization has installed
    /// its paired handlers. The matching parent must call [`Self::release_fork`]
    /// and the matching child must call [`Self::reset`]; no guard may survive
    /// between callbacks.
    pub unsafe fn hold(&self) {
        core::mem::forget(self.lock(|| os::fatal("unexpected fork bootstrap recovery")));
    }
    /// Release the bootstrap gate in the parent after a fork.
    ///
    /// # Safety
    /// The matching prepare handler must have called [`Self::hold`], and no live
    /// guard or protected-value reference may remain.
    pub unsafe fn release_fork(&self) {
        // SAFETY: The parent atfork handler releases a gate held by its matching prepare handler;
        // no value guard survives the callback boundary.
        unsafe { self.gate.release_fork() };
    }
    /// Reset the inherited bootstrap state in a fork child.
    ///
    /// # Safety
    /// Call only in the single surviving child after the matching prepare hook
    /// and before allocator use. No inherited guard may be used in the child.
    pub unsafe fn reset(&self) {
        // SAFETY: The atfork child has one surviving thread and no inherited live value
        // references; reset precedes any allocator use.
        unsafe { self.gate.reset() };
        self.process.store(os::process_id(), Ordering::Release);
    }
}
