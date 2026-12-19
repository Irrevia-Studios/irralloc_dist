//! Real std consumers and direct GlobalAlloc requests use the same startup DSO.
use core::ptr::NonNull;
use irralloc_allocator::Irralloc;
use std::alloc::{GlobalAlloc as _, Layout};

#[global_allocator]
static ALLOCATOR: Irralloc = Irralloc;

#[repr(align(8192))]
struct Aligned([u8; 8192]);

unsafe extern "C" {
    fn irralloc_malloc_object_size(pointer: *const u8) -> usize;
    fn irralloc_malloc(size: usize) -> *mut u8;
    fn irralloc_free(pointer: *mut u8);
    fn irralloc_last_allocation_failure() -> u32;
    fn __typed_alloc_v1_describe(pointer: *mut u8, out: *mut Descriptor) -> i32;
    fn fork() -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn dlsym(
        handle: *mut core::ffi::c_void,
        name: *const core::ffi::c_char,
    ) -> *mut core::ffi::c_void;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Descriptor {
    abi_version: u32,
    flags: u32,
    identity: [u8; 32],
    object_size: u64,
    object_alignment: u64,
    canonical_type: *const core::ffi::c_char,
}
fn routing_identity() -> [u8; 32] {
    // SAFETY: fresh exclusive allocations and valid aligned descriptor output;
    // both allocations are returned to their original adapter/native paths.
    unsafe {
        let layout = Layout::from_size_align(500, 16).unwrap();
        let rust = ALLOCATOR.alloc(layout);
        let native = irralloc_malloc(500);
        assert!(!rust.is_null() && !native.is_null());
        let mut descriptor = core::mem::MaybeUninit::<Descriptor>::uninit();
        assert_eq!(__typed_alloc_v1_describe(rust, descriptor.as_mut_ptr()), 0);
        let descriptor = descriptor.assume_init();
        assert_eq!(descriptor.flags & 1, 1);
        assert!(descriptor.canonical_type.is_null());
        let mut generic = core::mem::MaybeUninit::<Descriptor>::uninit();
        assert_eq!(__typed_alloc_v1_describe(native, generic.as_mut_ptr()), 0);
        assert_eq!(generic.assume_init().flags, 0);
        assert_ne!(rust.addr() / 4096, native.addr() / 4096);
        ALLOCATOR.dealloc(rust, layout);
        irralloc_free(native);
        descriptor.identity
    }
}

fn main() {
    let identity = routing_identity();
    for thread in (0..4)
        .map(|_| std::thread::spawn(routing_identity))
        .collect::<Vec<_>>()
    {
        assert_eq!(thread.join().unwrap(), identity);
    }
    // SAFETY: all fixture threads have joined. The child checks inherited
    // routing without retaining parent thread state and exits without unwinding.
    unsafe {
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            assert_eq!(routing_identity(), identity);
            _exit(0);
        }
        let mut status = 0;
        assert_eq!(waitpid(child, &mut status, 0), child);
        assert_eq!(status, 0);
    }
    let mut vector = Vec::new();
    for value in 0..100_000u32 {
        vector.push(value);
    }
    assert_eq!(vector[99_999], 99_999);
    let object = Box::new(Aligned([0x6c; 8192]));
    assert_eq!(core::ptr::from_ref(&*object).addr() % 8192, 0);
    assert_eq!(object.0[8191], 0x6c);
    let threads: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| vec![7u8; 300_001]))
        .collect();
    for thread in threads {
        assert!(
            thread
                .join()
                .expect("worker")
                .iter()
                .all(|&value| value == 7)
        );
    }
    // SAFETY: NonNull checks each allocation before access. Writes stay within
    // the requested layout, and reads cover only bytes initialized by zeroing
    // or writing. Failed realloc preserves the original allocation. Successful
    // realloc transfers ownership, and deallocation uses the current layout.
    unsafe {
        for alignment in [1, 2, 8, 16, 32, 64, 4096, 8192, 65536] {
            for size in [1, 37, 500, 4097, 300_001] {
                let mut layout = Layout::from_size_align(size, alignment).expect("layout");
                let mut pointer =
                    NonNull::new(ALLOCATOR.alloc_zeroed(layout)).expect("zeroed allocation");
                assert_eq!(pointer.addr().get() % alignment, 0);
                assert!(
                    std::slice::from_raw_parts(pointer.as_ptr(), size)
                        .iter()
                        .all(|&value| value == 0)
                );
                assert!(irralloc_malloc_object_size(pointer.as_ptr()) >= size);
                pointer.write_bytes(0x6c, size);
                for next in [size + 300_001, 1] {
                    let copy = layout.size().min(next);
                    let replacement =
                        NonNull::new(ALLOCATOR.realloc(pointer.as_ptr(), layout, next))
                            .expect("resized allocation");
                    assert_eq!(replacement.addr().get() % alignment, 0);
                    assert!(
                        std::slice::from_raw_parts(replacement.as_ptr(), copy)
                            .iter()
                            .all(|&value| value == 0x6c)
                    );
                    pointer = replacement;
                    layout = Layout::from_size_align(next, alignment).expect("new layout");
                }
                ALLOCATOR.dealloc(pointer.as_ptr(), layout);
            }
        }
        // Use the existing native mmap fault injector to reject a replacement
        // for both native realloc and the wrapper's over-aligned copy path.
        let symbol = dlsym(core::ptr::null_mut(), c"fixture_arm".as_ptr());
        assert!(!symbol.is_null());
        let arm: unsafe extern "C" fn(i32) = std::mem::transmute(symbol);
        for alignment in [16, 8192] {
            let layout = Layout::from_size_align(500, alignment).expect("failure layout");
            let pointer = NonNull::new(ALLOCATOR.alloc(layout)).expect("allocation before resize");
            let usable = irralloc_malloc_object_size(pointer.as_ptr());
            pointer.write_bytes(0x3a, layout.size());
            arm(1);
            assert!(
                ALLOCATOR
                    .realloc(pointer.as_ptr(), layout, 64 * 1024 * 1024)
                    .is_null()
            );
            assert_eq!(irralloc_malloc_object_size(pointer.as_ptr()), usable);
            assert!(
                std::slice::from_raw_parts(pointer.as_ptr(), layout.size())
                    .iter()
                    .all(|&value| value == 0x3a)
            );
            ALLOCATOR.dealloc(pointer.as_ptr(), layout);
        }
        let impossible =
            Layout::from_size_align(1usize << 62, 16).expect("valid but unavailable layout");
        let layout = Layout::new::<u64>();
        let retained = NonNull::new(ALLOCATOR.alloc(layout)).expect("allocation before failure");
        assert!(ALLOCATOR.alloc(impossible).is_null());
        assert!(ALLOCATOR.alloc_zeroed(impossible).is_null());
        let resource_failure = 1;
        assert_eq!(irralloc_last_allocation_failure(), resource_failure);
        ALLOCATOR.dealloc(retained.as_ptr(), layout);
        assert_eq!(irralloc_last_allocation_failure(), resource_failure);
    }
    println!(
        "Rust global allocator: alignment, zeroing, resize, failure preservation, Box/Vec and threads pass"
    );
}
