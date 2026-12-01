//! Linux LP64 memory interface. Every mapping begins inaccessible.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Public mapping/copy inputs undergo range and alignment checks; raw additions/subtractions are confined to established reservations or bounded slices."
)]
use crate::random::Random;
use core::ffi::{c_int, c_long, c_void};

pub const PAGE: usize = 4096;
pub const ENOMEM: c_int = 12;
pub const EINVAL: c_int = 22;
pub const EALREADY: c_int = 114;
pub const EBUSY: c_int = 16;
pub const EPERM: c_int = 1;
// ABI: These private declarations exactly match the definitions in
// native/abi.c; both operate only on the calling thread's fixed-width TLS cell.
unsafe extern "C" {
    fn irralloc_failure_reason_get() -> u32;
    fn irralloc_failure_reason_set(reason: u32);
}
pub fn allocation_failure(reason: u32) {
    // SAFETY: the matching private native bridge only writes this thread's TLS.
    unsafe { irralloc_failure_reason_set(reason) };
}
pub fn failure_reason() -> u32 {
    // SAFETY: the matching private native bridge reads this thread's TLS.
    unsafe { irralloc_failure_reason_get() }
}
#[repr(C)]
struct Timespec {
    seconds: c_long,
    nanoseconds: c_long,
}
const _: () = assert!(
    core::mem::size_of::<Timespec>() == 16
        && core::mem::align_of::<Timespec>() == 8
        && core::mem::offset_of!(Timespec, nanoseconds) == 8,
    "invalid Linux LP64 clock result layout"
);
pub fn monotonic_seconds() -> u64 {
    let mut time = Timespec {
        seconds: 0,
        nanoseconds: 0,
    };
    // SAFETY: CLOCK_MONOTONIC (1) and this exclusive initialized, aligned
    // repr(C) timespec match the Linux LP64 libc interface. libc selects the
    // vDSO where available and retains the kernel fallback; no pointer escapes.
    if unsafe { clock_gettime(1, core::ptr::from_mut(&mut time)) } != 0 {
        fatal("monotonic clock unavailable");
    }
    u64::try_from(time.seconds).unwrap_or_else(|_| fatal("invalid monotonic clock"))
}
pub const RW: c_int = 3;
pub const BASELINE_USER_LIMIT: usize = 1 << 47;
const WIDE_USER_LIMIT: usize = 1 << 56;
static LABEL_FAILURE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
// Detection is immutable after its first observation. A missing feature or an
// application environment variable must never select reduced kernel guarantees.
static GVISOR: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static GVISOR_NOTICES: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

fn probe_gvisor() -> bool {
    // SAFETY: Linux x86-64 openat (257), a static NUL-terminated path, and
    // O_RDONLY|O_CLOEXEC|O_NOFOLLOW. Every scalar operand is a native word.
    let fd = unsafe {
        syscall(
            257,
            -100i64,
            c"/proc/gvisor/kernel_is_gvisor".as_ptr(),
            0xA_0000usize,
            0usize,
            0usize,
            0usize,
        )
    };
    if fd < 0 {
        return false;
    }
    // Linux LP64 statfs occupies 120 bytes; this aligned 128-byte buffer bounds
    // the entire kernel write. Only f_type is inspected. The descriptor is
    // private to this probe and closed before returning.
    let mut statfs = [0i64; 16];
    let mut contents = [0u8; 8];
    // SAFETY: fstatfs (138) writes its fixed ABI record into the bounded buffer;
    // fd is a live descriptor returned above. No references escape the syscall.
    let procfs = unsafe { syscall(138, fd, statfs.as_mut_ptr(), 0usize, 0usize, 0usize, 0usize) }
        == 0
        && statfs[0] == 0x9_FA0;
    let count = if procfs {
        // SAFETY: read (0) receives a live private descriptor and the exact
        // writable stack-buffer extent. Short/failed reads cannot authenticate.
        unsafe {
            syscall(
                0,
                fd,
                contents.as_mut_ptr(),
                contents.len(),
                0usize,
                0usize,
                0usize,
            )
        }
    } else {
        -1
    };
    // SAFETY: close (3) consumes only this probe's descriptor; no pointer operands.
    let closed = unsafe { syscall(3, fd, 0usize, 0usize, 0usize, 0usize, 0usize) } == 0;
    closed && count == 7 && contents.get(..7) == Some(b"gvisor\n")
}
fn detected_gvisor() -> bool {
    use core::sync::atomic::Ordering;
    let known = GVISOR.load(Ordering::Acquire);
    if known != 0 {
        return known == 2;
    }
    let saved = errno();
    let detected = if probe_gvisor() { 2 } else { 1 };
    set_errno(saved);
    GVISOR
        .compare_exchange(0, detected, Ordering::AcqRel, Ordering::Acquire)
        .map_or_else(|observed| observed, |_| detected)
        == 2
}
pub fn gvisor_compat() -> bool {
    crate::config::GVISOR_COMPAT && detected_gvisor()
}
fn gvisor_notice(bit: u8, message: &[u8]) {
    if GVISOR_NOTICES.fetch_or(bit, core::sync::atomic::Ordering::Relaxed) & bit == 0 {
        diagnostic(message);
    }
}

// ABI: These declarations use the Linux x86-64 LP64/libc ABI enforced by
// this crate's target gate. Call sites document each pointer, extent, variadic
// operand, callback, and ownership requirement before crossing this boundary.
unsafe extern "C" {
    fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
    fn mmap(
        p: *mut c_void,
        n: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        off: i64,
    ) -> *mut c_void;
    fn mprotect(p: *mut c_void, n: usize, prot: c_int) -> c_int;
    fn munmap(p: *mut c_void, n: usize) -> c_int;
    fn madvise(p: *mut c_void, n: usize, advice: c_int) -> c_int;
    pub fn syscall(number: c_long, ...) -> c_long;
    fn __errno_location() -> *mut c_int;
    fn abort() -> !;
    fn sysconf(name: c_int) -> c_long;
    pub fn pthread_atfork(
        a: unsafe extern "C" fn(),
        b: unsafe extern "C" fn(),
        c: unsafe extern "C" fn(),
    ) -> c_int;
    pub fn fwrite(p: *const c_void, size: usize, count: usize, file: *mut c_void) -> usize;
    fn pkey_alloc(flags: u32, access: u32) -> c_int;
    fn pkey_free(key: c_int) -> c_int;
    fn pkey_mprotect(p: *mut c_void, n: usize, prot: c_int, key: c_int) -> c_int;
    fn pkey_set(key: c_int, access: u32) -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
}

pub fn errno() -> c_int {
    // SAFETY: libc supplies this thread's valid errno cell; no reference to it escapes the
    // immediate scalar access.
    unsafe { *__errno_location() }
}
pub fn set_errno(value: c_int) {
    // SAFETY: libc supplies a writable thread-local errno cell; this immediate write does not
    // expose it to another thread.
    unsafe {
        *__errno_location() = value;
    }
}
pub fn round(n: usize, alignment: usize) -> Option<usize> {
    if !alignment.is_power_of_two() {
        return None;
    }
    n.checked_add(alignment.checked_sub(1)?)
        .map(|x| x & !(alignment - 1))
}
pub fn page(n: usize) -> Option<usize> {
    round(n, PAGE)
}
/// Checks address arithmetic, not the readability or ownership of foreign storage.
pub fn check_range(p: usize, n: usize) {
    if p == 0 || n > usize::MAX / 2 || p.checked_add(n).is_none() {
        fatal("invalid pointer range");
    }
}
pub fn check_copy(source: usize, destination: usize, n: usize) {
    check_range(source, n);
    check_range(destination, n);
    if n != 0 && source < destination + n && destination < source + n {
        fatal("overlapping allocator copy");
    }
}
fn check_mapping(p: usize, n: usize) {
    check_range(p, n);
    if !p.is_multiple_of(PAGE) {
        fatal("invalid mapping alignment")
    }
}
pub fn diagnostic(bytes: &[u8]) {
    let mut at = 0;
    while at < bytes.len() {
        let remaining = &bytes[at..];
        // libc write is a cancellation point. Allocator gates and Rust frames
        // cannot be abandoned by cancellation, so use libc's non-cancelling
        // syscall entry rather than the write wrapper.
        // SAFETY: Linux x86-64 write (1), descriptor 2, and a live bounded slice;
        // all variadic scalar operands use the native word width. No pointer
        // escapes the call, and libc translates errors to -1 and errno.
        let r = unsafe {
            syscall(
                1,
                2usize,
                remaining.as_ptr(),
                remaining.len(),
                0usize,
                0usize,
                0usize,
            )
        };
        if r > 0 {
            let Ok(written) = usize::try_from(r) else {
                break;
            };
            if written > remaining.len() {
                break;
            }
            at += written;
        } else if r != -1 || errno() != 4 {
            break;
        }
    }
}
pub fn fatal(message: &str) -> ! {
    diagnostic(b"[irralloc] fatal allocator error: ");
    diagnostic(message.as_bytes());
    diagnostic(b"\n");
    // SAFETY: abort has no pointer operands and cannot return into Rust; it terminates the
    // process without unwinding allocator state.
    unsafe { abort() }
}
pub fn abort_now() -> ! {
    // SAFETY: abort has no pointer operands and cannot return into Rust.
    unsafe { abort() }
}
pub fn process_id() -> u32 {
    // Linux x86-64 getpid, used only during bootstrap and policy selection.
    // SAFETY: The x86-64 Linux getpid syscall has no pointer operands; unused variadic registers
    // are supplied as full-width zero words.
    let pid = unsafe { syscall(39, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize) };
    let pid = u32::try_from(pid).unwrap_or_else(|_| fatal("invalid process ID"));
    if pid == 0 || pid >= 1 << 31 {
        fatal("unsupported process ID");
    }
    pid
}
pub fn release_key(key: c_int) {
    // SAFETY: This nonnegative key was obtained during private bootstrap and has no published
    // user remaining on this recovery path.
    if key >= 0 && unsafe { pkey_free(key) } != 0 {
        fatal("failed to release inherited bootstrap protection key");
    }
}
pub fn check_platform() {
    // SAFETY: sysconf receives the Linux page-size selector and no pointers; the result is
    // checked before accepting the compiled page geometry.
    if unsafe { sysconf(30) }
        != c_long::try_from(PAGE).unwrap_or_else(|_| fatal("invalid page geometry"))
    {
        fatal("unsupported runtime page size");
    }
    // Report unavailable MPK before a gVisor memory-advice rejection obscures
    // the explicitly requested enforcement requirement. A successful probe is
    // released; state initialization still obtains and validates its own key.
    if crate::config::ENFORCE_METADATA && detected_gvisor() {
        release_key(allocate_key());
    }
}
pub fn allocate_key() -> c_int {
    if !crate::config::SEAL_METADATA && !crate::config::ENFORCE_METADATA {
        return -1;
    }
    // SAFETY: pkey_alloc receives valid zero flags/rights and no pointers; a negative result is
    // handled by the selected enforcement policy.
    let k = unsafe { pkey_alloc(0, 0) };
    if k < 0 && crate::config::ENFORCE_METADATA {
        if detected_gvisor() {
            fatal(
                "requested metadata sealing unavailable: CONFIG_ENFORCE_METADATA requires MPK; gVisor pkey_alloc failed",
            );
        }
        fatal(
            "requested metadata sealing unavailable: CONFIG_ENFORCE_METADATA requires MPK; pkey_alloc failed (unavailable, denied, or exhausted)",
        );
    }
    if k < 0 && gvisor_compat() {
        gvisor_notice(
            16,
            b"[irralloc] gVisor compatibility: MPK unavailable; metadata uses ordinary mprotect\n",
        );
    }
    k
}
pub fn metadata_rw(p: usize, n: usize) -> bool {
    check_mapping(p, n);
    let key = crate::state::metadata_key();
    if !crate::config::ENFORCE_METADATA && (!crate::config::SEAL_METADATA || key < 0) {
        // Without an allocated key, ordinary mprotect has the required
        // semantics. Enforced MPK must still take the key-dependent path.
        return protect(p, n, RW);
    }
    // SAFETY: The reservation extent and page alignment were checked; the internal caller owns
    // these metadata pages and publishes no inaccessible Rust references. Failure goes
    // through required enforcement or ordinary mprotect handling.
    if unsafe { pkey_mprotect(ptr(p).cast(), n, RW, key) } == 0 {
        true
    } else {
        if !crate::config::ENFORCE_METADATA {
            return protect(p, n, RW);
        }
        if errno() != ENOMEM {
            fatal("non-ENOMEM metadata protection failure");
        }
        false
    }
}
pub fn access(enable: bool) {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    let key = crate::state::metadata_key();
    // SAFETY: The published key is permanent. pkey_set changes only this thread's permissions;
    // guarded allocator operations close access after their protected references expire.
    if key >= 0 && unsafe { pkey_set(key, u32::from(!enable)) } != 0 {
        fatal("metadata access control failure");
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}
pub struct Access;
impl Access {
    pub fn open() -> Self {
        access(true);
        Self
    }
}
impl Drop for Access {
    fn drop(&mut self) {
        access(false);
    }
}
pub fn label(p: usize, n: usize, name: &'static [u8]) {
    if crate::config::LABEL_MEMORY && name.last() != Some(&0) {
        fatal("unterminated mapping label");
    }
    if crate::config::LABEL_MEMORY
        // SAFETY: The internal label is a static NUL-terminated byte slice; the mapping interval
        // remains owned, and prctl scalar variadic arguments use the native word width.
        && unsafe { prctl(0x5356_4d41, 0usize, p, n, name.as_ptr()) } != 0
        && !LABEL_FAILURE.swap(true, core::sync::atomic::Ordering::Relaxed)
    {
        if crate::config::WARNINGS_ARE_ERRORS {
            fatal("mapping labels unavailable");
        }
        diagnostic(b"[irralloc] warning: mapping labels unavailable\n");
    }
}

/// Returned addresses expose provenance so address-derived pointers can be
/// reconstructed within these mmap allocations; no Rust references cross `PROT_NONE`.
pub fn reserve(n: usize, rng: &mut Random) -> Option<usize> {
    reserve_with_flags(n, 0x22, -1, rng)
}
pub fn reserve_policy(n: usize, fd: c_int, rng: &mut Random) -> Option<usize> {
    reserve_with_flags(n, 1, fd, rng)
}
pub fn policy_file() -> c_int {
    // Linux x86-64 memfd_create. Require a non-executable inode whose
    // execution permission is sealed. Only recognized, explicitly enabled
    // gVisor compatibility may retry without MFD_NOEXEC_SEAL.
    const MFD_CLOEXEC: u32 = 0x0001;
    const MFD_ALLOW_SEALING: u32 = 0x0002;
    const MFD_NOEXEC_SEAL: u32 = 0x0008;
    const F_SEAL_EXEC: c_long = 0x0020;
    // SAFETY: Only valid full-width scalar syscall operands and a static NUL-terminated memfd
    // name are supplied. The returned descriptor/seals/sizing result is checked before
    // policy mapping.
    let mut fd = unsafe {
        syscall(
            319,
            c"irralloc type policy".as_ptr(),
            c_long::from(MFD_CLOEXEC | MFD_ALLOW_SEALING | MFD_NOEXEC_SEAL),
            0usize,
            0usize,
            0usize,
            0usize,
        )
    };
    if fd == -1 && errno() == EINVAL && gvisor_compat() {
        // SAFETY: same live static name and native-width operands as above.
        // This explicit gVisor-only exception drops MFD_NOEXEC_SEAL alone.
        fd = unsafe {
            syscall(
                319,
                c"irralloc type policy".as_ptr(),
                c_long::from(MFD_CLOEXEC | MFD_ALLOW_SEALING),
                0usize,
                0usize,
                0usize,
                0usize,
            )
        };
        if fd >= 0 {
            gvisor_notice(
                2,
                b"[irralloc] gVisor compatibility: policy memfd lacks an execution seal\n",
            );
        }
    }
    let fd = c_int::try_from(fd).unwrap_or_else(|_| fatal("invalid policy file descriptor"));
    if fd < 0 {
        fatal("sealed shared type policy unavailable: memfd_create failed");
    }
    // F_GET_SEALS must confirm the execution seal before sizing or mapping.
    // SAFETY: Only valid full-width scalar syscall operands and a static NUL-terminated memfd
    // name are supplied. The returned descriptor/seals/sizing result is checked before
    // policy mapping.
    let seals = unsafe {
        syscall(
            72,
            c_long::from(fd),
            1034i64,
            0usize,
            0usize,
            0usize,
            0usize,
        )
    };
    if seals < 0 || (seals & F_SEAL_EXEC == 0 && !gvisor_compat()) {
        fatal("sealed shared type policy unavailable: F_SEAL_EXEC missing");
    }
    if seals & F_SEAL_EXEC == 0 {
        gvisor_notice(
            2,
            b"[irralloc] gVisor compatibility: policy memfd lacks an execution seal\n",
        );
    }
    // SAFETY: Only valid full-width scalar syscall operands and a static NUL-terminated memfd
    // name are supplied. The returned descriptor/seals/sizing result is checked before
    // policy mapping.
    if unsafe {
        syscall(
            77,
            c_long::from(fd),
            c_long::try_from(PAGE * 3).unwrap_or_else(|_| fatal("invalid policy geometry")),
            0usize,
            0usize,
            0usize,
            0usize,
        )
    } != 0
    {
        fatal("failed to size shared type policy");
    }
    fd
}
pub fn seal_policy_file(fd: c_int) {
    // F_ADD_SEALS: SEAL, SHRINK, GROW, FUTURE_WRITE. The existing owner alias
    // keeps its write capability; ordinary Linux rejects later writable views.
    // SAFETY: The allocator owns this live policy descriptor; the full-width fcntl seal operands
    // are valid and failure aborts before publication.
    let mut result = unsafe {
        syscall(
            72,
            c_long::from(fd),
            1033i64,
            0x17i64,
            0usize,
            0usize,
            0usize,
        )
    };
    if result != 0 && errno() == EINVAL && gvisor_compat() {
        // SAFETY: same owned descriptor and F_ADD_SEALS command as above;
        // retain SEAL/SHRINK/GROW when the emulator rejects FUTURE_WRITE.
        result = unsafe { syscall(72, c_long::from(fd), 1033i64, 7i64, 0usize, 0usize, 0usize) };
    }
    if result != 0 {
        fatal("sealed shared type policy unavailable: F_SEAL_FUTURE_WRITE failed");
    }
    // SAFETY: F_GET_SEALS reads only this live policy descriptor. Required
    // SEAL/SHRINK/GROW bits are verified even in compatibility mode.
    let seals = unsafe {
        syscall(
            72,
            c_long::from(fd),
            1034i64,
            0usize,
            0usize,
            0usize,
            0usize,
        )
    };
    if seals < 0 || seals & 7 != 7 {
        fatal("sealed shared type policy unavailable: required seals missing");
    }
    // A seal bit accepted by an emulator does not prove enforcement. A fresh
    // shared writable view must be rejected; never write through this probe.
    // SAFETY: owned fd is sized to three pages; a non-fixed one-page mapping
    // creates no aliasing Rust references and is unmapped before publication.
    let probe = unsafe { mmap(core::ptr::null_mut(), PAGE, RW, 1, fd, 0) };
    if probe.expose_provenance() != usize::MAX {
        unmap(probe.expose_provenance(), PAGE);
        if !gvisor_compat() {
            fatal("sealed shared type policy unavailable: F_SEAL_FUTURE_WRITE not enforced");
        }
        gvisor_notice(4, b"[irralloc] gVisor compatibility: future writable policy mappings are not kernel-sealed\n");
    } else if errno() != EPERM && errno() != 13 {
        fatal("could not verify F_SEAL_FUTURE_WRITE enforcement");
    }
}
pub fn close_policy_file(fd: c_int) {
    // SAFETY: The allocator owns this live descriptor and closes it exactly once; no pointer
    // arguments are supplied.
    if unsafe { syscall(3, c_long::from(fd), 0usize, 0usize, 0usize, 0usize, 0usize) } != 0 {
        fatal("failed to close shared type policy descriptor");
    }
}
pub fn exclude_from_fork(p: usize, n: usize) {
    check_mapping(p, n);
    // MADV_DONTFORK removes the owner's write-capable alias from descendants.
    // SAFETY: check_mapping validated this owned policy-writer extent; MADV_DONTFORK changes
    // inheritance without invalidating current references.
    if unsafe { madvise(ptr(p).cast(), n, 10) } != 0 {
        fatal("failed to exclude policy writer from fork");
    }
}
pub fn wipe_on_fork(p: usize, n: usize) {
    check_mapping(p, n);
    // MADV_WIPEONFORK clears private anonymous authority in every descendant,
    // including raw fork/clone callers that bypass pthread_atfork callbacks.
    // SAFETY: the caller owns this checked private anonymous mapping; advice
    // changes child contents without invalidating any current-process pointer.
    if unsafe { madvise(ptr(p).cast(), n, 18) } != 0 {
        if errno() == EINVAL && gvisor_compat() {
            gvisor_notice(1, b"[irralloc] gVisor compatibility: raw fork/clone authority wipe unavailable; libc fork callback clears authority\n");
            return;
        }
        fatal("failed to clear policy authority across fork");
    }
}
fn reserve_with_flags(n: usize, flags: c_int, fd: c_int, rng: &mut Random) -> Option<usize> {
    if n == 0 || n > WIDE_USER_LIMIT - BASELINE_USER_LIMIT || !n.is_multiple_of(PAGE) {
        set_errno(ENOMEM);
        return None;
    }
    // A non-fixed hint above the four-level window opts into Linux's wider
    // search on LA57 systems. Older kernels may ignore it and return low memory.
    // Keep the entire suggested extent below the five-level user boundary.
    let room = WIDE_USER_LIMIT - BASELINE_USER_LIMIT;
    let hint = BASELINE_USER_LIMIT + rng.uniform(room.saturating_sub(n) / PAGE + 1) * PAGE;
    // SAFETY: mmap receives a checked page-sized length, a hint without dereferencing it, valid
    // flags and an owned fd or -1. Failure is checked before exposing provenance; the
    // returned mapping starts inaccessible.
    let mut p = unsafe { mmap(ptr(hint).cast(), n, 0, flags, fd, 0) };
    if p.expose_provenance() == usize::MAX {
        // An unsupported hint or an exhausted high range must not prevent the
        // ordinary kernel-selected placement from succeeding.
        // SAFETY: mmap receives a checked page-sized length, a hint without dereferencing it,
        // valid flags and an owned fd or -1. Failure is checked before exposing
        // provenance; the returned mapping starts inaccessible.
        p = unsafe { mmap(core::ptr::null_mut(), n, 0, flags, fd, 0) };
    }
    if p.expose_provenance() == usize::MAX {
        // Linux reports EAGAIN when MCL_FUTURE would exceed RLIMIT_MEMLOCK.
        // Both placement attempts failed without creating a mapping; expose
        // this resource limit through the allocator's ENOMEM convention.
        if errno() == 11 {
            set_errno(ENOMEM);
        }
        if errno() != ENOMEM {
            fatal("non-ENOMEM mmap failure");
        }
        None
    } else {
        Some(p.expose_provenance())
    }
}
/// An ENOMEM result may leave part of the owned interval with new permissions.
/// Callers must discard unreturned storage or restore any required old policy.
pub fn protect(p: usize, n: usize, prot: c_int) -> bool {
    if n == 0 {
        return true;
    }
    check_mapping(p, n);
    // SAFETY: check_mapping validated the page-aligned owned extent. Internal callers retain no
    // Rust payload references across revoking access; ordinary failures are classified
    // before returning.
    if unsafe { mprotect(ptr(p).cast(), n, prot) } == 0 {
        true
    } else {
        if errno() != ENOMEM {
            fatal("non-ENOMEM mprotect failure");
        }
        false
    }
}
pub fn protect_required(p: usize, n: usize, prot: c_int) {
    if !protect(p, n, prot) {
        fatal("failed to establish required memory protection");
    }
}
pub fn unmap(p: usize, n: usize) {
    if n != 0 {
        check_mapping(p, n);
        if !n.is_multiple_of(PAGE) {
            fatal("invalid unmap length")
        }
    }
    // SAFETY: check_mapping validated the owned extent; internal callers have detached metadata
    // and retain no Rust references into the unmapped reservation.
    if n != 0 && unsafe { munmap(ptr(p).cast(), n) } != 0 {
        fatal("munmap failure");
    }
}
pub fn purge(p: usize, n: usize) {
    if n != 0 {
        check_mapping(p, n);
    }
    // SAFETY: check_mapping validated the owned page extent. Callers own dead
    // storage or explicitly destructive retired storage; no Rust payload
    // reference survives MADV_DONTNEED_LOCKED (24).
    if n != 0 && unsafe { madvise(ptr(p).cast(), n, 24) } != 0 {
        if errno() != EINVAL || !gvisor_compat() {
            fatal("madvise failure");
        }
        // SAFETY: the same checked dead-storage extent is private/anonymous.
        // MADV_DONTNEED retains eager discard semantics without the locked-VMA
        // extension, which this gVisor revision does not implement.
        if unsafe { madvise(ptr(p).cast(), n, 4) } != 0 {
            fatal("gVisor MADV_DONTNEED fallback failed");
        }
        gvisor_notice(
            8,
            b"[irralloc] gVisor compatibility: purge uses MADV_DONTNEED\n",
        );
    }
}
pub fn guarded(n: usize, guard: usize, writable: bool, rng: &mut Random) -> Option<usize> {
    let total = n.checked_add(guard.checked_mul(2)?)?;
    let base = reserve(total, rng)?;
    let user = base + guard;
    install_guard(base, guard);
    install_guard(user + n, guard);
    if writable && !protect(user, n, RW) {
        unmap(base, total);
        return None;
    }
    Some(user)
}
/// Permanent inaccessible ranges only. Unsupported kernel advice leaves the
/// existing `PROT_NONE` mapping in place; it never changes user-page permissions.
pub fn install_guard(p: usize, n: usize) {
    if crate::config::KERNEL_GUARDS && n != 0 {
        check_mapping(p, n);
        // Linux MADV_GUARD_INSTALL adds PTE guard markers where supported.
        // The existing inaccessible mapping remains required independently.
        if n <= 16 * PAGE {
            // SAFETY: The checked guard extent is page aligned, owned and already inaccessible;
            // advice is optional and no user or Rust payload reference points into it.
            let _: c_int = unsafe { madvise(ptr(p).cast(), n, 102) };
        } else {
            // Huge metadata guard reservations must not eagerly acquire huge
            // page-table footprints. Mark only their boundary pages.
            // SAFETY: The checked guard extent is page aligned, owned and already inaccessible;
            // advice is optional and no user or Rust payload reference points into it.
            let _: c_int = unsafe { madvise(ptr(p).cast(), PAGE, 102) };
            // SAFETY: The checked guard extent is page aligned, owned and already inaccessible;
            // advice is optional and no user or Rust payload reference points into it.
            let _: c_int = unsafe { madvise(ptr(p + n - PAGE).cast(), PAGE, 102) };
        }
    }
}
pub const fn ptr(address: usize) -> *mut u8 {
    core::ptr::with_exposed_provenance_mut(address)
}
/// Constructs a typed raw pointer after validating its alignment. Ownership,
/// readable extent and exclusive access are still the caller's responsibility.
pub fn pointer<T>(address: usize) -> *mut T {
    if !address.is_multiple_of(core::mem::align_of::<T>()) {
        fatal("invalid metadata pointer alignment");
    }
    core::ptr::with_exposed_provenance_mut(address)
}
pub fn seed(buf: &mut [u8]) {
    let mut at = 0;
    while at < buf.len() {
        let remaining = &mut buf[at..];
        // libc getrandom can cancel or acquire its own RNG-state locks. Reseeds
        // run under allocator gates and in the fork child callback; neither may
        // unwind or depend on libc's per-thread RNG state.
        // SAFETY: Linux x86-64 getrandom (318), a live mutable slice bounding
        // the output, and valid zero flags with native-width variadic operands.
        // No pointer escapes; libc translates errors to -1 and errno, and the
        // loop retains partial progress and retries EINTR.
        let n = unsafe {
            syscall(
                318,
                remaining.as_mut_ptr(),
                remaining.len(),
                0usize,
                0usize,
                0usize,
                0usize,
            )
        };
        if n == -1 && errno() == 4 {
            continue;
        }
        if n <= 0 {
            fatal("getrandom failed");
        }
        let n = usize::try_from(n).unwrap_or_else(|_| fatal("invalid getrandom length"));
        if n > remaining.len() {
            fatal("invalid getrandom length");
        }
        at += n;
    }
}
