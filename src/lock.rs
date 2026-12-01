//! Nonallocating Linux futex mutex. State/value access is scoped to a guard.
#[path = "lock_gate.rs"]
mod gate;
use core::{
    cell::UnsafeCell,
    marker::PhantomData,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicU32, Ordering},
};

#[repr(align(64))]
pub struct Mutex<T> {
    gate: AtomicU32,
    value: UnsafeCell<T>,
}
// SAFETY: acquisition has Acquire ordering; only its unique guard exposes T.
// Release unlocks it, and fork raw access requires every relevant gate held.
unsafe impl<T: Send> Sync for Mutex<T> {}
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            gate: AtomicU32::new(0),
            value: UnsafeCell::new(value),
        }
    }
    pub fn lock(&self) -> Guard<'_, T> {
        gate::acquire(&self.gate);
        Guard {
            mutex: self,
            thread_bound: PhantomData,
        }
    }
    fn unlock(&self) {
        gate::release(&self.gate);
    }
    /// Release a gate acquired by [`hold`].
    ///
    /// # Safety
    /// Call only from the parent handler paired with the prepare handler that
    /// called `hold` on this mutex. No live guard or reference to the protected
    /// value may remain.
    pub unsafe fn release_fork(&self) {
        self.unlock();
    }
    /// Reset an inherited gate in a fork child.
    ///
    /// # Safety
    /// Call only in the single surviving child after a fork, before concurrent
    /// use of this mutex. No inherited guard or reference to the protected value
    /// may be used in the child.
    pub unsafe fn reset(&self) {
        self.gate.store(0, Ordering::Relaxed);
    }
    /// Access the protected value without acquiring this mutex.
    ///
    /// # Safety
    /// The caller must exclusively own initialization of the value or hold this
    /// mutex's gate through the complete access. The returned pointer must not
    /// be used after that exclusivity ends.
    pub const unsafe fn raw(&self) -> *mut T {
        self.value.get()
    }
}
pub struct Guard<'a, T> {
    mutex: &'a Mutex<T>,
    // A guard must stay within its thread's metadata-access scope. This also
    // prevents auto-Sync from exposing a merely Send T through shared guards.
    thread_bound: PhantomData<*mut T>,
}
impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this live guard uniquely holds the Acquire/Release gate.
        unsafe { &*self.mutex.value.get() }
    }
}
impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the unique guard and mutable borrow exclude other value access.
        unsafe { &mut *self.mutex.value.get() }
    }
}
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.mutex.unlock();
    }
}

#[allow(
    clippy::mem_forget,
    reason = "Atfork holds the gate across C callback boundaries; parent/child handlers explicitly release/reset it."
)]
/// Hold a mutex gate across fork callback boundaries.
///
/// # Safety
/// Call only from a fork prepare handler that guarantees a paired parent
/// handler will call [`Mutex::release_fork`] and a paired child handler will
/// call [`Mutex::reset`]. No guard or protected-value reference may cross the
/// callback boundary.
pub unsafe fn hold<T>(mutex: &Mutex<T>) {
    core::mem::forget(mutex.lock());
}
