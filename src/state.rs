#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Compile-time total reservation bounds fit the Linux LP64 user range; runtime offsets partition that checked reservation and class indices are loop-bounded."
)]
use crate::{
    bootstrap::InitLock,
    config, geometry as g,
    large::Large,
    lock::Mutex,
    os,
    random::Random,
    slab::{self, Class},
    types::{POOL_BYTES, Pool},
};
use core::{
    mem,
    sync::atomic::{AtomicI32, AtomicPtr, AtomicUsize, Ordering},
};

#[repr(align(4096))]
struct ReadOnly {
    state: AtomicPtr<State>,
    type_base: AtomicUsize,
    key: AtomicI32,
}
const _: () = assert!(
    mem::size_of::<ReadOnly>() == os::PAGE,
    "invalid state invariant: mem::size_of::<ReadOnly>() == os::PAGE"
);
static RO: ReadOnly = ReadOnly {
    state: AtomicPtr::new(core::ptr::null_mut()),
    type_base: AtomicUsize::new(0),
    key: AtomicI32::new(-1),
};
static INIT: InitLock = InitLock::new();
static PENDING_METADATA: AtomicUsize = AtomicUsize::new(0);
static PENDING_METADATA_BYTES: AtomicUsize = AtomicUsize::new(0);
static PENDING_SLABS: AtomicUsize = AtomicUsize::new(0);
static ARENA_COUNTER: AtomicUsize = AtomicUsize::new(0);
// ABI: These private declarations exactly match native/abi.c. The backing
// initial-exec TLS cell stores only a null or permanently mapped State pointer.
unsafe extern "C" {
    fn irralloc_bootstrap_state_get() -> *mut core::ffi::c_void;
    fn irralloc_bootstrap_state_set(state: *mut core::ffi::c_void);
}
pub struct State {
    pub slab_start: usize,
    pub canaries: crate::canary::Keys,
    pub rust_identity: crate::rust_allocator::Identity,
    pub types: Mutex<Pool>,
    pub large: Mutex<Large>,
    pub domains: Mutex<crate::isolation::Domains>,
    // Monotonic bounds of permanent isolated user mappings. Most non-slab
    // lookups can reject this range without taking the domains mutex.
    pub isolated_low: AtomicUsize,
    pub isolated_high: AtomicUsize,
    pub samples: Mutex<crate::sampling::Samples>,
    pub interop: Mutex<crate::interop::Registry>,
    pub classes: [Mutex<Class>; g::ARENAS * g::CLASSES],
}
const STATE_BYTES: usize = (mem::size_of::<State>() + os::PAGE - 1) & !(os::PAGE - 1);
const SLAB_META_BYTES: usize = {
    let mut bytes = 0;
    let mut class = 0;
    while class < g::CLASSES {
        bytes += slab::metadata_bytes(g::CLASS_REGION, class);
        class += 1;
    }
    bytes
};
const METADATA_BYTES: usize =
    STATE_BYTES + SLAB_META_BYTES * g::ARENAS + crate::large::TABLE_BYTES * 2 + POOL_BYTES;
// Keep the configured permanent reservations within the four-level user
// address budget, even though individual mappings may land above it on LA57.
const _: () = assert!(
    g::SLAB_REGION
        + METADATA_BYTES
        + g::REAL_CLASS_REGION * 2
        + config::ISOLATED_VA_BUDGET
        + config::GUARDED_SLOTS * 3 * os::PAGE
        + 7 * os::PAGE
        < os::BASELINE_USER_LIMIT,
    "configured allocator reservations exceed the four-level user address budget"
);
pub fn metadata_key() -> i32 {
    RO.key.load(Ordering::Relaxed)
}
pub fn type_base() -> usize {
    RO.type_base.load(Ordering::Acquire)
}
pub fn existing() -> Option<&'static State> {
    let mut p = RO.state.load(Ordering::Acquire);
    if p.is_null() {
        // SAFETY: Acquire publication or initializer-local TLS yields a fully built, permanent
        // aligned State. Metadata is committed before publication and no mutable State
        // reference escapes initialization.
        p = unsafe { irralloc_bootstrap_state_get() }.cast::<State>();
    }
    if p.is_null() {
        None
    } else {
        // SAFETY: Acquire publication or initializer-local TLS yields a fully built, permanent
        // aligned State. Metadata is committed before publication and no mutable State
        // reference escapes initialization.
        Some(unsafe { &*p })
    }
}
pub fn get() -> &'static State {
    existing().unwrap_or_else(initialize)
}
pub fn ready_for_policy() {
    get();
    drop(INIT.lock(recover_bootstrap));
}
pub fn arena() -> usize {
    // ABI: These private declarations exactly match native/abi.c. The
    // fixed-width initial-exec TLS slot belongs exclusively to this thread.
    unsafe extern "C" {
        fn irralloc_thread_arena_get() -> u32;
        fn irralloc_thread_arena_set(value: u32);
    }
    if g::ARENAS == 1 {
        return 0;
    }
    // SAFETY: The native initial-exec TLS accessors use matching fixed-width signatures; this
    // thread exclusively owns its TLS slot, and indices are bounded to configured arenas
    // before publication.
    let arena = usize::try_from(unsafe { irralloc_thread_arena_get() })
        .unwrap_or_else(|_| os::fatal("unsupported arena width"));
    if arena < g::ARENAS {
        return arena;
    }
    let new = g::arena_index(ARENA_COUNTER.fetch_add(1, Ordering::Relaxed), g::ARENAS);
    // SAFETY: The native initial-exec TLS accessors use matching fixed-width signatures; this
    // thread exclusively owns its TLS slot, and indices are bounded to configured arenas
    // before publication.
    unsafe {
        irralloc_thread_arena_set(
            u32::try_from(new).unwrap_or_else(|_| os::fatal("invalid arena index")),
        );
    }
    new
}
fn recover_bootstrap() {
    // Before handler registration, construction is private to the initializer.
    // The surviving child can discard the vanished initializer's mappings.
    // The shared process-family policy deliberately survives this recovery.
    let slabs = PENDING_SLABS.swap(0, Ordering::Relaxed);
    if slabs != 0 {
        os::unmap(slabs, g::SLAB_REGION);
    }
    let metadata = PENDING_METADATA.swap(0, Ordering::Relaxed);
    if metadata != 0 {
        os::unmap(metadata, PENDING_METADATA_BYTES.load(Ordering::Relaxed));
    }
    os::release_key(RO.key.swap(-1, Ordering::Relaxed));
    RO.type_base.store(0, Ordering::Relaxed);
    crate::interop::reset_bootstrap();
    // SAFETY: The fork-child recovery claimant exclusively discards unpublished private state and
    // clears only its own TLS pointer before allowing child initialization.
    unsafe { irralloc_bootstrap_state_set(core::ptr::null_mut()) };
}
// Initialization owns mappings, entropy and fork registration. Keep its large
// frame out of the published-state lookup used by ordinary allocation/free.
#[cold]
#[inline(never)]
fn initialize() -> &'static State {
    let guard = INIT.lock(recover_bootstrap);
    if let Some(s) = existing() {
        return s;
    }
    os::check_platform();
    crate::free_policy::initialize();
    let mut rng = Random::empty();
    rng.initialize();
    let key = os::allocate_key();
    RO.key.store(key, Ordering::Relaxed);
    let state_bytes = STATE_BYTES;
    let table_bytes = crate::large::TABLE_BYTES;
    let total = METADATA_BYTES;
    let guards = (rng.uniform(g::REAL_CLASS_REGION / os::PAGE) + 1) * os::PAGE;
    let base = os::guarded(total, guards, false, &mut rng)
        .unwrap_or_else(|| os::fatal("failed to reserve allocator metadata"));
    PENDING_METADATA_BYTES.store(total + guards * 2, Ordering::Relaxed);
    PENDING_METADATA.store(base - guards, Ordering::Release);
    if !os::metadata_rw(base, state_bytes) {
        os::fatal("failed to commit allocator state");
    }
    // Fresh anonymous mappings are zero-filled. All State field bit patterns
    // accept zero; leave large quarantine arrays demand-paged instead of
    // eagerly touching every configured entry.
    let slab_start = os::reserve(g::SLAB_REGION, &mut rng)
        .unwrap_or_else(|| os::fatal("failed to reserve slab region"));
    PENDING_SLABS.store(slab_start, Ordering::Release);
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    unsafe {
        core::ptr::addr_of!((*os::pointer::<State>(base)).slab_start)
            .cast_mut()
            .write(slab_start);
        core::ptr::addr_of_mut!((*os::pointer::<State>(base)).canaries)
            .write(crate::canary::Keys::new(&mut rng));
    }
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    let s = unsafe { &*os::pointer::<State>(base) };
    os::label(slab_start, g::SLAB_REGION, b"irralloc slabs\0");
    let mut offset = base + state_bytes;
    for arena in 0..g::ARENAS {
        for class in 0..g::CLASSES {
            // SAFETY: INIT excludes state initialization and the fresh mapping is aligned,
            // committed and zero-valid for every field. Raw value initialization is
            // exclusive and loop-bounded; TLS exposes only the fully built State during
            // synchronous atfork registration.
            let c = unsafe { &mut *s.classes[arena * g::CLASSES + class].raw() };
            c.initialize(
                class,
                arena,
                slab_start
                    + arena * g::ARENA_REGION
                    + class * g::REAL_CLASS_REGION
                    + (rng.uniform(g::CLASS_REGION / os::PAGE - 1) + 1) * os::PAGE,
                offset,
                g::CLASS_REGION,
                &mut rng,
            );
            offset += slab::metadata_bytes(g::CLASS_REGION, class);
        }
    }
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    unsafe {
        (&mut *s.large.raw()).initialize(offset, offset + table_bytes, &mut rng);
        (&mut *s.types.raw()).start = offset + table_bytes * 2;
        (&mut *s.domains.raw()).rng.derive(&mut rng);
        (&mut *s.samples.raw()).rng.derive(&mut rng);
    }
    os::label(base, total, b"irralloc metadata\0");
    RO.type_base
        .store(offset + table_bytes * 2, Ordering::Release);
    // libc may allocate while registering handlers. Expose the fully built
    // state only to this thread until registration is complete.
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    unsafe { irralloc_bootstrap_state_set(os::pointer::<State>(base).cast()) };
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    if unsafe { os::pthread_atfork(before_fork, after_fork, child_fork) } != 0 {
        os::fatal("pthread_atfork failed");
    }
    RO.state
        .store(os::pointer::<State>(base), Ordering::Release);
    os::protect_required(
        core::ptr::addr_of!(RO).expose_provenance(),
        mem::size_of::<ReadOnly>(),
        1,
    );
    // SAFETY: INIT excludes state initialization and the fresh mapping is aligned, committed and
    // zero-valid for every field. Raw value initialization is exclusive and loop-bounded;
    // TLS exposes only the fully built State during synchronous atfork registration.
    unsafe { irralloc_bootstrap_state_set(core::ptr::null_mut()) };
    PENDING_SLABS.store(0, Ordering::Relaxed);
    PENDING_METADATA.store(0, Ordering::Relaxed);
    os::access(false);
    drop(guard);
    s
}
/// Acquire every allocator gate for the registered fork prepare callback.
///
/// # Safety
/// This function may be invoked only by libc as the prepare handler registered
/// by `initialize`, while the fully initialized allocator state remains live.
/// One matching parent or child callback must follow before allocator reuse.
unsafe extern "C" fn before_fork() {
    // SAFETY: INIT and resize admission have stopped initialization/movers. Registered prepare
    // acquires all gates in allocation lock order; raw registry access occurs only after
    // its gate is held and no value guard crosses callbacks.
    unsafe { INIT.hold() };
    // SAFETY: Paired fork callbacks release or reset this status gate. Take it
    // before the allocator locks and keep the observation stable across fork.
    unsafe { crate::lock::hold(&crate::runtime::RESTART_OBSERVATION) };
    crate::references::before_fork();
    // SAFETY: INIT and resize admission have stopped initialization/movers. Registered prepare
    // acquires all gates in allocation lock order; raw registry access occurs only after
    // its gate is held and no value guard crosses callbacks.
    unsafe { crate::free_policy::before_fork() };
    os::access(true);
    let s = get();
    // SAFETY: INIT and resize admission have stopped initialization and
    // movers. Metadata access is open and the paired callback releases or
    // resets every gate.
    unsafe { crate::fork_locks::hold(s) };
    os::access(false);
}
/// Release every inherited allocator gate in the fork parent.
///
/// # Safety
/// This function may be invoked only by libc in the parent after a successful
/// matching [`before_fork`] callback. No protected-value reference may have
/// escaped the prepare callback.
unsafe extern "C" fn after_fork() {
    os::access(true);
    let s = get();
    // SAFETY: The matching prepare owns the gates and left no references
    // alive. Metadata access is open and admission is still closed.
    unsafe { crate::fork_locks::release_parent(s) };
    os::access(false);
    // SAFETY: The matching prepare callback owns every gate and left no value references alive.
    // Parent releases gates while metadata access is open, then reopens
    // admission.
    unsafe { crate::free_policy::after_fork() };
    crate::references::after_fork();
    // SAFETY: The matching prepare holds this gate without a live value guard.
    unsafe { crate::runtime::RESTART_OBSERVATION.release_fork() };
    // SAFETY: The matching prepare callback owns every gate and left no value references alive.
    // Parent releases gates while metadata access is open, then reopens
    // admission.
    unsafe { INIT.release_fork() };
}
/// Reset every inherited allocator gate in the fork child.
///
/// # Safety
/// This function may be invoked only by libc in the sole surviving child after
/// a successful matching [`before_fork`] callback and before allocator use.
/// Inherited guards and references must not be used in the child.
unsafe extern "C" fn child_fork() {
    os::access(true);
    let s = get();
    // SAFETY: Only the surviving child runs this callback after prepare drained movers and held
    // all gates. It resets private gates/reseeds initialized values before allocator
    // reuse; no inherited guard or reference can access them.
    unsafe {
        s.types.reset();
        s.interop.reset();
        s.large.reset();
        (&mut *s.large.raw()).rng.initialize();
        (&*s.domains.raw()).visit(|class| {
            class.reset();
            (&mut *class.raw()).rng.initialize();
        });
        s.domains.reset();
        (&mut *s.domains.raw()).rng.initialize();
        s.samples.reset();
        (&mut *s.samples.raw()).rng.initialize();
        for c in &s.classes {
            c.reset();
            (&mut *c.raw()).rng.initialize();
        }
        crate::free_policy::child_fork();
        crate::references::child_fork();
        crate::runtime::RESTART_OBSERVATION.reset();
        INIT.reset();
    }
    os::access(false);
}
// LINK INVARIANT: The production link verifies this unique ELF section entry. Priority
// 101 runs after policy/atfork setup and before the optional Rust adapter.
#[used]
#[unsafe(link_section = ".init_array.00101")]
static EARLY_INIT: extern "C" fn() = early_init;
extern "C" fn early_init() {
    if config::SELF_INIT {
        get();
    }
}
