//! Linux x86-64 LP64 interfaces for allocator mappings, process state and diagnostics.
//! Allocator reservations start inaccessible.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Public mapping/copy inputs undergo range and alignment checks; raw additions/subtractions are confined to established reservations or bounded slices."
)]
use crate::{config, random::Random};
use core::{
    ffi::{c_int, c_long, c_void},
    sync::atomic::{AtomicBool, AtomicU8, Ordering, compiler_fence},
};

pub const PAGE: usize = 4096;
pub const ENOMEM: c_int = 12;
pub const EINVAL: c_int = 22;
pub const EALREADY: c_int = 114;
pub const EBUSY: c_int = 16;
pub const EPERM: c_int = 1;
const EINTR: c_int = 4;
const EAGAIN: c_int = 11;
const EACCES: c_int = 13;

const SYS_READ: c_long = 0;
const SYS_WRITE: c_long = 1;
const SYS_CLOSE: c_long = 3;
const SYS_GETPID: c_long = 39;
const SYS_FCNTL: c_long = 72;
const SYS_FTRUNCATE: c_long = 77;
const SYS_FSTATFS: c_long = 138;
const SYS_OPENAT: c_long = 257;
const SYS_GETRANDOM: c_long = 318;
const SYS_MEMFD_CREATE: c_long = 319;

const SC_PAGESIZE: c_int = 30;
const CLOCK_MONOTONIC: c_int = 1;
const STDERR_FILENO: usize = 2;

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

// ABI: These declarations use the Linux x86-64 LP64/libc ABI enforced by
// this crate's target gate. Call sites document their pointer, extent, variadic
// operand, callback and ownership requirements.
unsafe extern "C" {
    fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn madvise(address: *mut c_void, length: usize, advice: c_int) -> c_int;
    pub fn syscall(number: c_long, ...) -> c_long;
    fn __errno_location() -> *mut c_int;
    fn abort() -> !;
    fn sysconf(name: c_int) -> c_long;
    pub fn pthread_atfork(
        prepare: unsafe extern "C" fn(),
        parent: unsafe extern "C" fn(),
        child: unsafe extern "C" fn(),
    ) -> c_int;
    pub fn fwrite(buffer: *const c_void, size: usize, count: usize, file: *mut c_void) -> usize;
    fn pkey_alloc(flags: u32, access: u32) -> c_int;
    fn pkey_free(key: c_int) -> c_int;
    fn pkey_mprotect(address: *mut c_void, length: usize, protection: c_int, key: c_int) -> c_int;
    fn pkey_set(key: c_int, access: u32) -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
}

// ABI: These declarations match native/abi.c and operate only on the
// calling thread's fixed-width TLS cell.
unsafe extern "C" {
    fn irralloc_failure_reason_get() -> u32;
    fn irralloc_failure_reason_set(reason: u32);
}

pub fn allocation_failure(reason: u32) {
    // SAFETY: the matching native bridge writes only this thread's TLS.
    unsafe { irralloc_failure_reason_set(reason) };
}

pub fn failure_reason() -> u32 {
    // SAFETY: the matching native bridge reads only this thread's TLS.
    unsafe { irralloc_failure_reason_get() }
}

/// Keep the last allocation result across a nonallocating API call.
pub struct PreserveAllocationFailure(u32);

impl PreserveAllocationFailure {
    pub fn new() -> Self {
        Self(failure_reason())
    }
}

impl Drop for PreserveAllocationFailure {
    fn drop(&mut self) {
        allocation_failure(self.0);
    }
}

pub fn errno() -> c_int {
    // SAFETY: libc supplies this thread's live errno cell. The scalar read
    // retains no pointer or reference to it.
    unsafe { *__errno_location() }
}

pub fn set_errno(value: c_int) {
    // SAFETY: libc supplies this thread's writable errno cell. The scalar
    // write does not expose it to another thread.
    unsafe {
        *__errno_location() = value;
    }
}

pub fn diagnostic(bytes: &[u8]) {
    let mut offset = 0;
    while offset < bytes.len() {
        let remaining = &bytes[offset..];
        // The libc write wrapper is a cancellation point. Use the non-cancelling
        // syscall entry while allocator gates or Rust frames may be active.
        // SAFETY: write receives stderr and a live bounded slice. Scalar
        // variadic operands are native words. No pointer escapes, and libc
        // translates an error to -1 and errno.
        let result = unsafe {
            syscall(
                SYS_WRITE,
                STDERR_FILENO,
                remaining.as_ptr(),
                remaining.len(),
                0usize,
                0usize,
                0usize,
            )
        };
        if result == -1 && errno() == EINTR {
            continue;
        }
        if result <= 0 {
            break;
        }
        let Ok(written) = usize::try_from(result) else {
            break;
        };
        if written > remaining.len() {
            break;
        }
        offset += written;
    }
}

pub fn fatal(message: &str) -> ! {
    diagnostic(b"[irralloc] fatal allocator error: ");
    diagnostic(message.as_bytes());
    diagnostic(b"\n");
    // SAFETY: abort takes no pointers and terminates without unwinding the
    // allocator state or returning into Rust.
    unsafe { abort() }
}

pub fn abort_now() -> ! {
    // SAFETY: abort takes no pointers and cannot return into Rust.
    unsafe { abort() }
}

pub fn monotonic_seconds() -> u64 {
    let mut time = Timespec {
        seconds: 0,
        nanoseconds: 0,
    };
    // SAFETY: The selector and the exclusive, initialized #[repr(C)] timespec
    // match the Linux LP64 libc interface. Libc selects the vDSO where
    // available and retains the kernel fallback. No pointer escapes.
    if unsafe { clock_gettime(CLOCK_MONOTONIC, core::ptr::from_mut(&mut time)) } != 0 {
        fatal("monotonic clock unavailable");
    }
    u64::try_from(time.seconds).unwrap_or_else(|_| fatal("invalid monotonic clock"))
}

pub fn process_id() -> u32 {
    // Only bootstrap and policy selection require a process ID.
    // SAFETY: Linux x86-64 getpid takes no pointers. All unused variadic
    // operands are full-width zero words.
    let pid = unsafe { syscall(SYS_GETPID, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize) };
    let pid = u32::try_from(pid).unwrap_or_else(|_| fatal("invalid process ID"));
    if pid == 0 || pid >= 1 << 31 {
        fatal("unsupported process ID");
    }
    pid
}

pub fn check_platform() {
    // SAFETY: sysconf receives the Linux page-size selector and no pointers.
    // Verify the runtime page size before using the compiled page geometry.
    if unsafe { sysconf(SC_PAGESIZE) }
        != c_long::try_from(PAGE).unwrap_or_else(|_| fatal("invalid page geometry"))
    {
        fatal("unsupported runtime page size");
    }
    // Check enforced MPK before a gVisor memory-advice error can obscure the
    // MPK requirement. Release the probe key. Initialization checks its own key.
    if config::ENFORCE_METADATA && detected_gvisor() {
        release_key(allocate_key());
    }
}

const AT_FDCWD: c_long = -100;
const O_CLOEXEC: usize = 0x8_0000;
const O_NOFOLLOW: usize = 0x2_0000;
const PROC_SUPER_MAGIC: c_long = 0x9_FA0;
const GVISOR_MARKER: &[u8; 7] = b"gvisor\n";
const GVISOR_UNCHECKED: u8 = 0;
const GVISOR_ABSENT: u8 = 1;
const GVISOR_PRESENT: u8 = 2;

// The first observed result is permanent. Only the runtime marker can select
// the reduced kernel contract. Missing kernel features and environment
// variables supply no evidence of gVisor.
static GVISOR: AtomicU8 = AtomicU8::new(GVISOR_UNCHECKED);
static GVISOR_NOTICES: AtomicU8 = AtomicU8::new(0);
const NOTICE_NO_WIPE_ON_FORK: u8 = 1;
const NOTICE_NO_EXEC_SEAL: u8 = 2;
const NOTICE_NO_FUTURE_WRITE_SEAL: u8 = 4;
const NOTICE_PURGE_FALLBACK: u8 = 8;
const NOTICE_NO_MPK: u8 = 16;

fn probe_gvisor() -> bool {
    // SAFETY: openat uses a static NUL-terminated path and opens it read-only
    // with CLOEXEC and NOFOLLOW. All scalar operands are native words.
    let marker_fd = unsafe {
        syscall(
            SYS_OPENAT,
            AT_FDCWD,
            c"/proc/gvisor/kernel_is_gvisor".as_ptr(),
            O_CLOEXEC | O_NOFOLLOW,
            0usize,
            0usize,
            0usize,
        )
    };
    if marker_fd < 0 {
        return false;
    }

    // Linux LP64 statfs writes 120 bytes into this aligned 128-byte buffer.
    // Only f_type is inspected. Keep this private fd until the probe finishes.
    let mut statfs = [0i64; 16];
    let mut contents = [0u8; GVISOR_MARKER.len() + 1];
    // SAFETY: fstatfs receives the live private fd and a bounded buffer for
    // its fixed ABI record. No reference escapes the call.
    let statfs_result = unsafe {
        syscall(
            SYS_FSTATFS,
            marker_fd,
            statfs.as_mut_ptr(),
            0usize,
            0usize,
            0usize,
            0usize,
        )
    };
    let on_procfs = statfs_result == 0 && statfs[0] == PROC_SUPER_MAGIC;
    let bytes_read = if on_procfs {
        // SAFETY: read receives the live private fd and the exact writable
        // stack-buffer extent. Short or failed reads cannot authenticate.
        unsafe {
            syscall(
                SYS_READ,
                marker_fd,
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
    // SAFETY: close takes no pointers and consumes only this probe's fd.
    let closed =
        unsafe { syscall(SYS_CLOSE, marker_fd, 0usize, 0usize, 0usize, 0usize, 0usize) } == 0;
    closed
        && usize::try_from(bytes_read) == Ok(GVISOR_MARKER.len())
        && contents.starts_with(GVISOR_MARKER)
}

fn detected_gvisor() -> bool {
    let cached = GVISOR.load(Ordering::Acquire);
    if cached != GVISOR_UNCHECKED {
        return cached == GVISOR_PRESENT;
    }
    let saved_errno = errno();
    let observed = if probe_gvisor() {
        GVISOR_PRESENT
    } else {
        GVISOR_ABSENT
    };
    set_errno(saved_errno);

    let published = match GVISOR.compare_exchange(
        GVISOR_UNCHECKED,
        observed,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => observed,
        Err(published) => published,
    };
    published == GVISOR_PRESENT
}

pub fn gvisor_compat() -> bool {
    config::GVISOR_COMPAT && detected_gvisor()
}

fn gvisor_notice(bit: u8, message: &[u8]) {
    if GVISOR_NOTICES.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        diagnostic(message);
    }
}

const PROT_NONE: c_int = 0;
pub const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
pub const RW: c_int = PROT_READ | PROT_WRITE;
const MAP_SHARED: c_int = 1;
const MAP_PRIVATE: c_int = 2;
const MAP_ANONYMOUS: c_int = 0x20;
const MAP_FAILED: usize = usize::MAX;
pub const BASELINE_USER_LIMIT: usize = 1 << 47;
const WIDE_USER_LIMIT: usize = 1 << 56;
const MADV_DONTNEED: c_int = 4;
const MADV_DONTFORK: c_int = 10;
const MADV_WIPEONFORK: c_int = 18;
const MADV_DONTNEED_LOCKED: c_int = 24;
const MADV_GUARD_INSTALL: c_int = 102;

pub fn round(length: usize, alignment: usize) -> Option<usize> {
    if !alignment.is_power_of_two() {
        return None;
    }
    let alignment_mask = alignment.checked_sub(1)?;
    length
        .checked_add(alignment_mask)
        .map(|rounded| rounded & !alignment_mask)
}

pub fn page(length: usize) -> Option<usize> {
    round(length, PAGE)
}

/// Checks address arithmetic. Callers establish readability and ownership.
pub fn check_range(address: usize, length: usize) {
    if address == 0 || length > usize::MAX / 2 || address.checked_add(length).is_none() {
        fatal("invalid pointer range");
    }
}

pub fn check_copy(source: usize, destination: usize, length: usize) {
    check_range(source, length);
    check_range(destination, length);
    if length != 0 && source < destination + length && destination < source + length {
        fatal("overlapping allocator copy");
    }
}

fn check_mapping(address: usize, length: usize) {
    check_range(address, length);
    if !address.is_multiple_of(PAGE) {
        fatal("invalid mapping alignment");
    }
}

pub const fn ptr(address: usize) -> *mut u8 {
    core::ptr::with_exposed_provenance_mut(address)
}

/// Constructs an aligned typed raw pointer. Callers establish ownership,
/// readable extent and exclusive access before using it.
pub fn pointer<T>(address: usize) -> *mut T {
    if !address.is_multiple_of(core::mem::align_of::<T>()) {
        fatal("invalid metadata pointer alignment");
    }
    core::ptr::with_exposed_provenance_mut(address)
}

/// Returns an address with exposed provenance for reconstructing pointers
/// within the reservation. No Rust reference crosses its initial `PROT_NONE`.
pub fn reserve(length: usize, rng: &mut Random) -> Option<usize> {
    reserve_with_flags(length, MAP_PRIVATE | MAP_ANONYMOUS, -1, rng)
}

pub fn reserve_policy(length: usize, fd: c_int, rng: &mut Random) -> Option<usize> {
    reserve_with_flags(length, MAP_SHARED, fd, rng)
}

fn reserve_with_flags(length: usize, flags: c_int, fd: c_int, rng: &mut Random) -> Option<usize> {
    let high_address_span = WIDE_USER_LIMIT - BASELINE_USER_LIMIT;
    if length == 0 || length > high_address_span || !length.is_multiple_of(PAGE) {
        set_errno(ENOMEM);
        return None;
    }

    // A non-fixed hint above the four-level window asks Linux to use the
    // wider LA57 range. Older kernels may choose a low address. Keep the
    // entire hinted extent below the five-level user boundary.
    let available_pages = high_address_span.saturating_sub(length) / PAGE;
    let hint = BASELINE_USER_LIMIT + rng.uniform(available_pages + 1) * PAGE;
    // SAFETY: mmap receives a checked page-sized length, a numeric hint that
    // is never dereferenced, valid flags and either an owned fd or -1.
    // The result starts inaccessible. Compare it with MAP_FAILED before use.
    let mut address =
        unsafe { mmap(ptr(hint).cast(), length, PROT_NONE, flags, fd, 0) }.expose_provenance();
    if address == MAP_FAILED {
        // A failed high hint can still succeed with kernel-selected placement.
        // SAFETY: Same checked length, flags and descriptor as the first
        // call. NULL requests placement from the kernel. The returned
        // inaccessible range is usable only after checking for MAP_FAILED.
        address = unsafe { mmap(core::ptr::null_mut(), length, PROT_NONE, flags, fd, 0) }
            .expose_provenance();
    }
    if address != MAP_FAILED {
        return Some(address);
    }

    // Linux reports EAGAIN when MCL_FUTURE would exceed RLIMIT_MEMLOCK.
    // Both attempts left no mapping. Report this resource limit as ENOMEM.
    if errno() == EAGAIN {
        set_errno(ENOMEM);
    }
    if errno() != ENOMEM {
        fatal("non-ENOMEM mmap failure");
    }
    None
}

/// An ENOMEM result may leave part of the owned interval with new permissions.
/// Callers must discard unreturned storage or restore required permissions.
pub fn protect(address: usize, length: usize, protection: c_int) -> bool {
    if length == 0 {
        return true;
    }
    check_mapping(address, length);
    // SAFETY: The caller owns the checked, page-aligned extent and retains
    // no Rust payload references across revocation. Classify errors before
    // returning to the caller.
    if unsafe { mprotect(ptr(address).cast(), length, protection) } == 0 {
        return true;
    }
    if errno() != ENOMEM {
        fatal("non-ENOMEM mprotect failure");
    }
    false
}

pub fn protect_required(address: usize, length: usize, protection: c_int) {
    if !protect(address, length, protection) {
        fatal("failed to establish required memory protection");
    }
}

pub fn unmap(address: usize, length: usize) {
    if length == 0 {
        return;
    }
    check_mapping(address, length);
    if !length.is_multiple_of(PAGE) {
        fatal("invalid unmap length");
    }
    // SAFETY: The extent is checked and owned. Callers detached its metadata
    // and retain no Rust references into the unmapped reservation.
    if unsafe { munmap(ptr(address).cast(), length) } != 0 {
        fatal("munmap failure");
    }
}

pub fn purge(address: usize, length: usize) {
    if length == 0 {
        return;
    }
    check_mapping(address, length);
    // SAFETY: The caller owns this checked page range as dead or
    // destructively retired storage. No payload reference survives discard.
    if unsafe { madvise(ptr(address).cast(), length, MADV_DONTNEED_LOCKED) } == 0 {
        return;
    }
    if errno() != EINVAL || !gvisor_compat() {
        fatal("madvise failure");
    }
    // SAFETY: The same checked dead storage is private and anonymous.
    // MADV_DONTNEED keeps eager discard without the unsupported locked-VMA
    // extension.
    if unsafe { madvise(ptr(address).cast(), length, MADV_DONTNEED) } != 0 {
        fatal("gVisor MADV_DONTNEED fallback failed");
    }
    gvisor_notice(
        NOTICE_PURGE_FALLBACK,
        b"[irralloc] gVisor compatibility: purge uses MADV_DONTNEED\n",
    );
}

pub fn guarded(length: usize, guard: usize, writable: bool, rng: &mut Random) -> Option<usize> {
    let total = length.checked_add(guard.checked_mul(2)?)?;
    let base = reserve(total, rng)?;
    let user = base + guard;
    install_guard(base, guard);
    install_guard(user + length, guard);
    if writable && !protect(user, length, RW) {
        unmap(base, total);
        return None;
    }
    Some(user)
}

/// Applies optional guard advice to permanently inaccessible ranges.
/// The existing `PROT_NONE` mapping provides the permissions.
pub fn install_guard(address: usize, length: usize) {
    if !config::KERNEL_GUARDS || length == 0 {
        return;
    }
    check_mapping(address, length);
    // MADV_GUARD_INSTALL can add page-table guard markers. The inaccessible
    // mapping is required independently of advice availability.
    if length <= 16 * PAGE {
        // SAFETY: The checked extent is owned, page-aligned and already
        // inaccessible. No user or Rust payload reference points into it.
        let _: c_int = unsafe { madvise(ptr(address).cast(), length, MADV_GUARD_INSTALL) };
        return;
    }
    // Mark only the boundary pages of large reservations to bound their
    // page-table footprint.
    // SAFETY: The first page lies in the checked owned inaccessible guard
    // range. No user or Rust payload reference points into it.
    let _: c_int = unsafe { madvise(ptr(address).cast(), PAGE, MADV_GUARD_INSTALL) };
    let last_page = address + length - PAGE;
    // SAFETY: The last page lies in the same checked inaccessible guard
    // range. No user or Rust payload reference points into it.
    let _: c_int = unsafe { madvise(ptr(last_page).cast(), PAGE, MADV_GUARD_INSTALL) };
}

const PR_SET_VMA: c_int = 0x5356_4d41;
const PR_SET_VMA_ANON_NAME: usize = 0;
static LABEL_FAILURE: AtomicBool = AtomicBool::new(false);

pub fn label(address: usize, length: usize, name: &'static [u8]) {
    if !config::LABEL_MEMORY {
        return;
    }
    if name.last() != Some(&0) {
        fatal("unterminated mapping label");
    }
    // SAFETY: The label is static and NUL-terminated. The interval remains
    // owned, and prctl scalar variadic arguments are native words.
    let result = unsafe {
        prctl(
            PR_SET_VMA,
            PR_SET_VMA_ANON_NAME,
            address,
            length,
            name.as_ptr(),
        )
    };
    if result == 0 || LABEL_FAILURE.swap(true, Ordering::Relaxed) {
        return;
    }
    if config::WARNINGS_ARE_ERRORS {
        fatal("mapping labels unavailable");
    }
    diagnostic(b"[irralloc] warning: mapping labels unavailable\n");
}

pub fn release_key(key: c_int) {
    // SAFETY: A nonnegative key came from private bootstrap and has no
    // published user remaining on this recovery path.
    if key >= 0 && unsafe { pkey_free(key) } != 0 {
        fatal("failed to release inherited bootstrap protection key");
    }
}

pub fn allocate_key() -> c_int {
    if !config::SEAL_METADATA && !config::ENFORCE_METADATA {
        return -1;
    }
    // SAFETY: pkey_alloc receives valid zero flags/rights and no pointers.
    // The selected enforcement policy determines how to handle failure.
    let key = unsafe { pkey_alloc(0, 0) };
    if key >= 0 {
        return key;
    }
    if config::ENFORCE_METADATA {
        if detected_gvisor() {
            fatal(
                "requested metadata sealing unavailable: CONFIG_ENFORCE_METADATA requires MPK; gVisor pkey_alloc failed",
            );
        }
        fatal(
            "requested metadata sealing unavailable: CONFIG_ENFORCE_METADATA requires MPK; pkey_alloc failed (unavailable, denied, or exhausted)",
        );
    }
    if gvisor_compat() {
        gvisor_notice(
            NOTICE_NO_MPK,
            b"[irralloc] gVisor compatibility: MPK unavailable; metadata uses ordinary mprotect\n",
        );
    }
    key
}

/// Commit previously inaccessible metadata pages, restoring their protection
/// on a recoverable failure before the caller can retry.
pub fn metadata_rw(address: usize, length: usize) -> bool {
    check_mapping(address, length);
    let key = crate::state::metadata_key();
    if config::ENFORCE_METADATA || (config::SEAL_METADATA && key >= 0) {
        // SAFETY: The caller owns these reserved, previously inaccessible
        // pages and publishes nothing until the keyed commit succeeds.
        if unsafe { pkey_mprotect(ptr(address).cast(), length, RW, key) } == 0 {
            return true;
        }
        if config::ENFORCE_METADATA && errno() != ENOMEM {
            fatal("non-ENOMEM metadata protection failure");
        }
    }
    if !config::ENFORCE_METADATA && protect(address, length, RW) {
        return true;
    }
    // Either protection call may have enabled part of this range. Restore the
    // inaccessible reservation before reporting failure; no published metadata
    // lies in it. This revokes access even when an MPK key was required.
    protect_required(address, length, PROT_NONE);
    set_errno(ENOMEM);
    false
}

pub fn access(enable: bool) {
    compiler_fence(Ordering::SeqCst);
    let key = crate::state::metadata_key();
    let disable_access = u32::from(!enable);
    // SAFETY: The published key is permanent. pkey_set changes access only
    // for this thread. Guarded operations close it after protected references
    // expire.
    if key >= 0 && unsafe { pkey_set(key, disable_access) } != 0 {
        fatal("metadata access control failure");
    }
    compiler_fence(Ordering::SeqCst);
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

const MFD_CLOEXEC: u32 = 0x0001;
const MFD_ALLOW_SEALING: u32 = 0x0002;
const MFD_NOEXEC_SEAL: u32 = 0x0008;
const F_ADD_SEALS: c_long = 1033;
const F_GET_SEALS: c_long = 1034;
const F_SEAL_SEAL: c_long = 0x0001;
const F_SEAL_SHRINK: c_long = 0x0002;
const F_SEAL_GROW: c_long = 0x0004;
const F_SEAL_FUTURE_WRITE: c_long = 0x0010;
const F_SEAL_EXEC: c_long = 0x0020;
const REQUIRED_POLICY_SEALS: c_long = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW;
pub const POLICY_MAPPING_BYTES: usize = PAGE * 3;
const NO_EXEC_SEAL_MESSAGE: &[u8] =
    b"[irralloc] gVisor compatibility: policy memfd lacks an execution seal\n";

fn create_policy_file(flags: u32) -> c_long {
    // SAFETY: memfd_create receives a static NUL-terminated name and
    // native-width flag operands. Its caller checks the fd, seals and size
    // before mapping the file.
    unsafe {
        syscall(
            SYS_MEMFD_CREATE,
            c"irralloc type policy".as_ptr(),
            c_long::from(flags),
            0usize,
            0usize,
            0usize,
            0usize,
        )
    }
}

fn policy_seals(fd: c_int) -> c_long {
    // SAFETY: The allocator owns the live fd. F_GET_SEALS receives only
    // native-width scalar operands and reads its seal flags.
    unsafe {
        syscall(
            SYS_FCNTL,
            c_long::from(fd),
            F_GET_SEALS,
            0usize,
            0usize,
            0usize,
            0usize,
        )
    }
}

pub fn policy_file() -> c_int {
    // Require a non-executable inode with an execution seal. Only the
    // recognized, explicitly enabled gVisor path can drop MFD_NOEXEC_SEAL.
    let base_flags = MFD_CLOEXEC | MFD_ALLOW_SEALING;
    let mut fd = create_policy_file(base_flags | MFD_NOEXEC_SEAL);
    if fd == -1 && errno() == EINVAL && gvisor_compat() {
        // The retry uses the same static name and full-width operands,
        // omitting only MFD_NOEXEC_SEAL.
        fd = create_policy_file(base_flags);
        if fd >= 0 {
            gvisor_notice(NOTICE_NO_EXEC_SEAL, NO_EXEC_SEAL_MESSAGE);
        }
    }
    let fd = c_int::try_from(fd).unwrap_or_else(|_| fatal("invalid policy file descriptor"));
    if fd < 0 {
        fatal("sealed shared type policy unavailable: memfd_create failed");
    }

    // Verify the execution seal before sizing or mapping the file.
    let seals = policy_seals(fd);
    if seals < 0 {
        fatal("sealed shared type policy unavailable: F_SEAL_EXEC missing");
    }
    if seals & F_SEAL_EXEC == 0 {
        if !gvisor_compat() {
            fatal("sealed shared type policy unavailable: F_SEAL_EXEC missing");
        }
        gvisor_notice(NOTICE_NO_EXEC_SEAL, NO_EXEC_SEAL_MESSAGE);
    }

    let length =
        c_long::try_from(POLICY_MAPPING_BYTES).unwrap_or_else(|_| fatal("invalid policy geometry"));
    // SAFETY: The allocator owns this live fd. ftruncate takes its fd and
    // checked native-width length as scalar operands. Require success
    // before mapping the policy.
    if unsafe {
        syscall(
            SYS_FTRUNCATE,
            c_long::from(fd),
            length,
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

fn add_policy_seals(fd: c_int, seals: c_long) -> c_long {
    // SAFETY: The allocator owns the live fd. The full-width F_ADD_SEALS
    // operands come from the supported masks below. The caller checks that
    // sealing succeeded before publication.
    unsafe {
        syscall(
            SYS_FCNTL,
            c_long::from(fd),
            F_ADD_SEALS,
            seals,
            0usize,
            0usize,
            0usize,
        )
    }
}

pub fn seal_policy_file(fd: c_int) {
    // The owner alias retains write capability. Ordinary Linux rejects new
    // writable views once F_SEAL_FUTURE_WRITE is in force.
    let mut result = add_policy_seals(fd, REQUIRED_POLICY_SEALS | F_SEAL_FUTURE_WRITE);
    if result != 0 && errno() == EINVAL && gvisor_compat() {
        // Keep SEAL, SHRINK and GROW on the same live descriptor when the
        // runtime rejects FUTURE_WRITE.
        result = add_policy_seals(fd, REQUIRED_POLICY_SEALS);
    }
    if result != 0 {
        fatal("sealed shared type policy unavailable: F_SEAL_FUTURE_WRITE failed");
    }
    // Verify the required seals even when compatibility mode is enabled.
    let seals = policy_seals(fd);
    if seals < 0 || seals & REQUIRED_POLICY_SEALS != REQUIRED_POLICY_SEALS {
        fatal("sealed shared type policy unavailable: required seals missing");
    }

    // An accepted seal bit alone does not establish enforcement. Try a fresh
    // shared writable view without writing through it.
    // SAFETY: The owned fd is sized to three pages. The non-fixed one-page
    // probe creates no aliasing Rust references and is unmapped before
    // publication if mmap succeeds.
    let probe =
        unsafe { mmap(core::ptr::null_mut(), PAGE, RW, MAP_SHARED, fd, 0) }.expose_provenance();
    if probe == MAP_FAILED {
        if errno() != EPERM && errno() != EACCES {
            fatal("could not verify F_SEAL_FUTURE_WRITE enforcement");
        }
        return;
    }

    unmap(probe, PAGE);
    if !gvisor_compat() {
        fatal("sealed shared type policy unavailable: F_SEAL_FUTURE_WRITE not enforced");
    }
    gvisor_notice(
        NOTICE_NO_FUTURE_WRITE_SEAL,
        b"[irralloc] gVisor compatibility: future writable policy mappings are not kernel-sealed\n",
    );
}

pub fn close_policy_file(fd: c_int) {
    // SAFETY: The allocator owns the live fd and closes it exactly once.
    // close takes no pointer operands.
    if unsafe {
        syscall(
            SYS_CLOSE,
            c_long::from(fd),
            0usize,
            0usize,
            0usize,
            0usize,
            0usize,
        )
    } != 0
    {
        fatal("failed to close shared type policy descriptor");
    }
}

pub fn exclude_from_fork(address: usize, length: usize) {
    check_mapping(address, length);
    // MADV_DONTFORK excludes the owner's writable alias from descendants.
    // SAFETY: The caller owns the checked policy-writer extent. The advice
    // changes inheritance while keeping current-process references valid.
    if unsafe { madvise(ptr(address).cast(), length, MADV_DONTFORK) } != 0 {
        fatal("failed to exclude policy writer from fork");
    }
}

pub fn wipe_on_fork(address: usize, length: usize) {
    check_mapping(address, length);
    // On ordinary Linux, WIPEONFORK clears private anonymous authority in
    // all descendants, including raw fork/clone outside pthread_atfork.
    // SAFETY: The caller owns the checked private anonymous mapping. The
    // advice changes child contents and leaves current pointers valid.
    if unsafe { madvise(ptr(address).cast(), length, MADV_WIPEONFORK) } == 0 {
        return;
    }
    if errno() != EINVAL || !gvisor_compat() {
        fatal("failed to clear policy authority across fork");
    }
    gvisor_notice(
        NOTICE_NO_WIPE_ON_FORK,
        b"[irralloc] gVisor compatibility: raw fork/clone authority wipe unavailable; libc fork callback clears authority\n",
    );
}

pub fn seed(buffer: &mut [u8]) {
    let mut offset = 0;
    while offset < buffer.len() {
        let remaining = &mut buffer[offset..];
        // The libc getrandom wrapper can cancel or acquire its own RNG locks.
        // Reseeds run under allocator gates and in the fork child callback.
        // They use the syscall entry to avoid unwinding or libc RNG state.
        // SAFETY: getrandom receives a live bounded mutable slice and
        // native-width zero flags. No pointer escapes. Libc translates errors
        // to -1 and errno. Keep partial progress and retry EINTR.
        let result = unsafe {
            syscall(
                SYS_GETRANDOM,
                remaining.as_mut_ptr(),
                remaining.len(),
                0usize,
                0usize,
                0usize,
                0usize,
            )
        };
        if result == -1 && errno() == EINTR {
            continue;
        }
        if result <= 0 {
            fatal("getrandom failed");
        }
        let filled = usize::try_from(result).unwrap_or_else(|_| fatal("invalid getrandom length"));
        if filled > remaining.len() {
            fatal("invalid getrandom length");
        }
        offset += filled;
    }
}
