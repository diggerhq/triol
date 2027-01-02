//! Reclaim display storage when X01 drops snapshots and temporary scanlines.
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

const CAPACITY: usize = 16 * 1024 * 1024;
const UNIT: usize = 128;
const SLOTS: usize = CAPACITY / UNIT;

// At each live allocation's first slot store its length. All other entries
// are zero. A scan always starts at zero and skips whole live allocations.
#[repr(C, align(128))]
struct Arena {
    bytes: UnsafeCell<[u8; CAPACITY]>,
    runs: UnsafeCell<[u32; SLOTS]>,
    busy: AtomicBool,
}

// SAFETY: the lock serializes all metadata access. Only owners of a live
// allocation access the corresponding bytes. No allocation occurs in IRQs.
unsafe impl Sync for Arena {}

impl Arena {
    fn with_runs<T>(&self, f: impl FnOnce(&mut [u32; SLOTS]) -> T) -> T {
        while self.busy.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // SAFETY: exclusively locked. Neither caller allocates or recurses.
        let result = f(unsafe { &mut *self.runs.get() });
        self.busy.store(false, Ordering::Release);
        result
    }
}

// SAFETY: reservations cover whole free slots and the caller must return
// the original live pointer exactly once. Metadata lies outside the payload.
unsafe impl GlobalAlloc for Arena {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = self.bytes.get().cast::<u8>();
        let count = layout.size().div_ceil(UNIT);
        self.with_runs(|runs| {
            let mut i = 0;
            let mut free = 0;
            while i < SLOTS {
                let used = runs[i] as usize;
                if used != 0 {
                    i += used;
                    free = 0;
                    continue;
                }
                if free != 0 || (base as usize + i * UNIT) & (layout.align() - 1) == 0 {
                    free += 1;
                    if free == count {
                        let first = i + 1 - count;
                        runs[first] = count as u32;
                        return base.wrapping_add(first * UNIT);
                    }
                }
                i += 1;
            }
            core::ptr::null_mut()
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        let offset = ptr as usize - self.bytes.get() as usize;
        self.with_runs(|runs| runs[offset / UNIT] = 0);
    }
}

#[cfg_attr(not(test), global_allocator)]
static DISPLAY_ARENA: Arena = Arena {
    bytes: UnsafeCell::new([0; CAPACITY]),
    runs: UnsafeCell::new([0; SLOTS]),
    busy: AtomicBool::new(false),
};

#[test]
fn reuse_with_live_neighbors() {
    let arena = &DISPLAY_ARENA;
    let layout = |size, align| Layout::from_size_align(size, align).unwrap();
    let whole = layout(CAPACITY, UNIT);
    let small = layout(UNIT + 1, 1);
    let frame = layout(800 * 600 * 4, 16384);
    // SAFETY: only successful allocations are accessed, within their layout,
    // and all deallocations use the corresponding original pointer and layout.
    unsafe {
        assert!(arena.alloc(layout(CAPACITY + 1, 1)).is_null());
        let left = arena.alloc(small);
        assert!(!left.is_null());
        left.add(UNIT).write(91);
        let hole = arena.alloc(frame);
        assert!(!hole.is_null());
        assert_eq!(hole as usize % frame.align(), 0);
        let right = arena.alloc(frame);
        assert!(!right.is_null());
        assert_ne!(right, hole);
        right.write(37);
        assert!(arena.alloc(whole).is_null());
        arena.dealloc(hole, frame);
        for _ in 0..64 {
            let p = arena.alloc(frame);
            assert_eq!(p, hole);
            p.write_bytes(0xab, frame.size());
            assert_eq!(left.add(UNIT).read(), 91);
            assert_eq!(right.read(), 37);
            arena.dealloc(p, frame);
        }
        arena.dealloc(left, small);
        arena.dealloc(right, frame);
        let all = arena.alloc(whole);
        assert!(!all.is_null());
        assert!(arena.alloc(small).is_null());
        arena.dealloc(all, whole);
    }
}
