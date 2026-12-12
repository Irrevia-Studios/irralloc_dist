//! One-shot type preferences shared with descendants, owned by the root.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Policy layout is a fixed three-page reservation, and every offset lies within that extent."
)]
use crate::{bootstrap::InitLock, lock, lock::Mutex, os, random::Random, state};
use core::sync::atomic::{
    AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicUsize, Ordering, compiler_fence,
};

#[repr(align(4096))]
struct Choice {
    // Bits 0/1/2 select free/realloc/reference checking; bit 3 freezes selection.
    choice: AtomicU8,
    _padding: [u8; 4095],
}
impl Choice {
    fn is_frozen(&self) -> bool {
        self.choice.load(Ordering::Acquire) & FROZEN != 0
    }
}
#[repr(align(4096))]
struct PolicyPage {
    shared: AtomicPtr<Choice>,
    writer: AtomicPtr<Choice>,
    owner: AtomicU32,
    authority: AtomicPtr<AtomicU8>,
}
// Private fixture geometry follows this compilation's randomized Rust layout.
pub const FIXTURE_LAYOUT: [usize; 4] = [
    core::mem::offset_of!(PolicyPage, shared),
    core::mem::offset_of!(PolicyPage, writer),
    core::mem::offset_of!(Choice, choice),
    core::mem::offset_of!(PolicyPage, owner),
];
const _: () = {
    assert!(
        core::mem::size_of::<Choice>() == os::PAGE,
        "invalid free_policy invariant: core::mem::size_of::<Choice>() == os::PAGE"
    );
    assert!(
        core::mem::size_of::<PolicyPage>() == os::PAGE,
        "invalid free_policy invariant: core::mem::size_of::<PolicyPage>() == os::PAGE"
    );
};
// This private descriptor becomes read-only at startup. The choice mapping is
// shared across fork, so a later root selection also reaches existing children.
#[unsafe(no_mangle)]
static irralloc_type_policy_page: PolicyPage = PolicyPage {
    shared: AtomicPtr::new(core::ptr::null_mut()),
    writer: AtomicPtr::new(core::ptr::null_mut()),
    owner: AtomicU32::new(0),
    authority: AtomicPtr::new(core::ptr::null_mut()),
};
static INITIALIZE: InitLock = InitLock::new();
static PENDING_SHARED_MAPPING: AtomicUsize = AtomicUsize::new(0);
static PENDING_AUTHORITY: AtomicUsize = AtomicUsize::new(0);
static PENDING_FILE: AtomicI32 = AtomicI32::new(-1);
static CONFIGURE: Mutex<()> = Mutex::new(());

pub const FREE: u32 = 1;
pub const REALLOC: u32 = 2;
pub const REFCOUNT: u32 = 4;
const MASK: u32 = FREE | REALLOC | REFCOUNT;
const FROZEN: u8 = 8;
const AUTHORITY_GRANTED: u8 = 1;

fn choice() -> Option<&'static Choice> {
    let pointer = irralloc_type_policy_page.shared.load(Ordering::Acquire);
    if pointer.is_null() {
        None
    } else {
        // The permanent, page-aligned mapping is committed before publication.
        // SAFETY: Acquire publication yields the permanent, page-aligned, committed Choice
        // mapping; its atomic representation is valid and it is never unmapped.
        Some(unsafe { &*pointer })
    }
}
fn protect_child_view() {
    if irralloc_type_policy_page.owner.load(Ordering::Relaxed) != os::process_id()
        && let Some(page) = choice()
    {
        os::protect_required(
            core::ptr::from_ref(page).expose_provenance(),
            os::PAGE,
            os::PROT_READ,
        );
    }
}
fn has_authority() -> bool {
    let pointer = irralloc_type_policy_page.authority.load(Ordering::Relaxed);
    if pointer.is_null() {
        return false;
    }
    // SAFETY: shared Choice publication follows initialization of this permanent
    // aligned read-only anonymous page. Ordinary Linux clears it across every
    // fork. Explicit gVisor compatibility clears it in the libc child callback;
    // raw clone lacks that guarantee (see docs/GVISOR.md).
    unsafe { (*pointer).load(Ordering::Relaxed) == AUTHORITY_GRANTED }
}

fn discard_unpublished_policy() {
    if choice().is_some() {
        return;
    }
    let shared = PENDING_SHARED_MAPPING.swap(0, Ordering::Relaxed);
    if shared != 0 {
        os::unmap(shared, os::POLICY_MAPPING_BYTES);
    }
    // Leave the inherited writer address alone. DONTFORK may have removed
    // the mapping, so another child mapping can own that hole. If fork
    // preceded DONTFORK, at most three inaccessible pages are retained.
    // Write access is enabled only after the advice.
    let authority = PENDING_AUTHORITY.swap(0, Ordering::Relaxed);
    if authority != 0 {
        os::unmap(authority, os::PAGE);
    }
    let fd = PENDING_FILE.swap(-1, Ordering::Relaxed);
    if fd >= 0 {
        os::close_policy_file(fd);
    }
}

fn initialize_authority_page(rng: &mut Random) -> *mut AtomicU8 {
    let authority = os::reserve(os::PAGE, rng)
        .unwrap_or_else(|| os::fatal("failed to reserve type policy authority"));
    PENDING_AUTHORITY.store(authority, Ordering::Release);
    os::wipe_on_fork(authority, os::PAGE);
    os::protect_required(authority, os::PAGE, os::RW);
    let authority = os::pointer::<AtomicU8>(authority);
    // SAFETY: initialization exclusively owns a committed, aligned, zero-valid
    // AtomicU8 page. It becomes immutable before any shared Choice publication.
    unsafe { (*authority).store(AUTHORITY_GRANTED, Ordering::Relaxed) };
    os::protect_required(authority.expose_provenance(), os::PAGE, os::PROT_READ);
    authority
}

fn map_policy_views(rng: &mut Random) -> (usize, usize) {
    let fd = os::policy_file();
    PENDING_FILE.store(fd, Ordering::Release);
    let writer_mapping = os::reserve_policy(os::POLICY_MAPPING_BYTES, fd, rng)
        .unwrap_or_else(|| os::fatal("failed to reserve type policy writer"));
    os::exclude_from_fork(writer_mapping, os::POLICY_MAPPING_BYTES);
    let writer_page = writer_mapping + os::PAGE;
    os::protect_required(writer_page, os::PAGE, os::RW);
    os::seal_policy_file(fd);
    os::protect_required(writer_page, os::PAGE, os::PROT_READ);
    let shared_mapping = os::reserve_policy(os::POLICY_MAPPING_BYTES, fd, rng)
        .unwrap_or_else(|| os::fatal("failed to reserve shared type policy"));
    PENDING_SHARED_MAPPING.store(shared_mapping, Ordering::Release);
    let shared_page = shared_mapping + os::PAGE;
    // Start read-only in every process, including children that fork before
    // lazy allocator initialization. Only the owner temporarily enables writes
    // while CONFIGURE and the registered fork gate serialize its selection.
    os::protect_required(shared_page, os::PAGE, os::PROT_READ);
    os::close_policy_file(fd);
    PENDING_FILE.store(-1, Ordering::Relaxed);
    (writer_page, shared_page)
}

pub fn initialize() {
    if choice().is_some() {
        protect_child_view();
        return;
    }
    let _guard = INITIALIZE.lock(discard_unpublished_policy);
    if choice().is_some() {
        protect_child_view();
        return;
    }

    os::check_platform();
    let mut rng = Random::empty();
    rng.initialize();
    let authority = initialize_authority_page(&mut rng);
    let (writer_page, shared_page) = map_policy_views(&mut rng);
    irralloc_type_policy_page
        .owner
        .store(os::process_id(), Ordering::Relaxed);
    irralloc_type_policy_page
        .writer
        .store(os::pointer::<Choice>(writer_page), Ordering::Relaxed);
    irralloc_type_policy_page
        .authority
        .store(authority, Ordering::Relaxed);
    irralloc_type_policy_page
        .shared
        .store(os::pointer::<Choice>(shared_page), Ordering::Release);
    os::protect_required(
        core::ptr::addr_of!(irralloc_type_policy_page).expose_provenance(),
        os::PAGE,
        os::PROT_READ,
    );
    PENDING_SHARED_MAPPING.store(0, Ordering::Relaxed);
    PENDING_AUTHORITY.store(0, Ordering::Relaxed);
}
pub fn selected() -> u32 {
    choice().map_or(0, |page| {
        u32::from(page.choice.load(Ordering::Acquire)) & MASK
    })
}
pub fn strict(operation: u32) -> bool {
    let strict_mask = if operation == REFCOUNT {
        MASK
    } else {
        operation
    };
    selected() & strict_mask != 0
}
pub fn configure(mode: u32) -> i32 {
    if mode & !MASK != 0 {
        os::set_errno(os::EINVAL);
        return -1;
    }
    let saved = os::errno();
    // Reject inherited authority before allocator/bootstrap initialization.
    // This also avoids touching a fork-excluded writer after raw fork, where
    // allocator atfork callbacks did not reset private initialization gates.
    if let Some(page) = choice() {
        if page.is_frozen() {
            os::set_errno(os::EALREADY);
            return -1;
        }
        if !has_authority() {
            os::set_errno(os::EPERM);
            return -1;
        }
    }
    state::ready_for_policy();
    let _guard = CONFIGURE.lock();
    let page = choice().unwrap_or_else(|| os::fatal("missing type policy"));
    if page.is_frozen() {
        os::set_errno(os::EALREADY);
        return -1;
    }
    // Numeric PIDs can coincide across namespaces. The authority page must also
    // identify this as the process retaining the writer alias. Kernel clearing
    // covers raw clone on ordinary Linux; gVisor compatibility has a narrower
    // libc-fork contract, documented separately.
    if irralloc_type_policy_page.owner.load(Ordering::Relaxed) != os::process_id()
        || !has_authority()
    {
        os::set_errno(os::EPERM);
        return -1;
    }
    let writer = irralloc_type_policy_page.writer.load(Ordering::Relaxed);
    // Only the original process has this permanent, DONTFORK mapping. The
    // ordinary Linux shared read view cannot become writable. Explicit gVisor
    // compatibility cannot claim that kernel-enforced restriction.
    // SAFETY: PID and the applicable fork-authority contract validate the process that
    // retains this initialized DONTFORK writer; CONFIGURE excludes other writers.
    let writer = unsafe { &*writer };
    os::protect_required(
        core::ptr::from_ref(writer).expose_provenance(),
        os::PAGE,
        os::RW,
    );
    compiler_fence(Ordering::SeqCst);
    writer.choice.store(
        u8::try_from(mode).unwrap_or_else(|_| os::fatal("invalid policy mask width")) | FROZEN,
        Ordering::Release,
    );
    compiler_fence(Ordering::SeqCst);
    os::protect_required(
        core::ptr::from_ref(writer).expose_provenance(),
        os::PAGE,
        os::PROT_READ,
    );
    compiler_fence(Ordering::SeqCst);
    os::set_errno(saved);
    0
}

/// Hold policy configuration across a fork.
///
/// # Safety
/// Call only from the registered fork prepare handler. Its matching parent or
/// child handler must run before any further policy operation.
pub unsafe fn before_fork() {
    // SAFETY: The registered prepare callback holds CONFIGURE until its matching parent/child
    // handler; no guard is exposed across callbacks.
    unsafe { lock::hold(&CONFIGURE) };
}
/// Release policy configuration in the parent after a fork.
///
/// # Safety
/// The matching prepare handler must have completed [`before_fork`] and left no
/// live guard or protected-value reference.
pub unsafe fn after_fork() {
    // SAFETY: The prepare handler acquired CONFIGURE and no guard remains; only the parent
    // releases that inherited gate.
    unsafe { CONFIGURE.release_fork() };
}
/// # Safety
/// Run only in the sole surviving fork child after the matching prepare hook,
/// before allocator use. Published private authority storage must remain live.
pub unsafe fn child_fork() {
    // SAFETY: Only the surviving fork child resets this private gate before policy use; ownership
    // and the shared selection remain intact.
    unsafe { CONFIGURE.reset() };
    if os::gvisor_compat() {
        let authority = irralloc_type_policy_page.authority.load(Ordering::Relaxed);
        if !authority.is_null() {
            let address = authority.expose_provenance();
            os::protect_required(address, os::PAGE, os::RW);
            // SAFETY: the registered child callback has one surviving thread;
            // this published, aligned private page was committed before fork.
            // Its COW write affects only this child and precedes all policy use.
            unsafe { (*authority).store(0, Ordering::Relaxed) };
            os::protect_required(address, os::PAGE, os::PROT_READ);
        }
    }
    protect_child_view();
}
// The small policy mapping is created even in lazy allocator builds, before a
// normal application can fork. Slab and type metadata remain lazily initialized.
// LINK INVARIANT: The production link verifies this unique ELF section entry. Priority
// 100 establishes policy and atfork state before allocator state at priority 101
// and before the optional Rust adapter at priority 102.
#[used]
#[unsafe(link_section = ".init_array.00100")]
static EARLY_POLICY: extern "C" fn() = early_policy;
extern "C" fn early_policy() {
    initialize();
}
