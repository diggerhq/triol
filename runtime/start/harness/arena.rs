//! One boot, one display client. Keep allocations live until QEMU powers off.
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

const CAPACITY: usize = 16 * 1024 * 1024;
struct Arena {
    bytes: UnsafeCell<[u8; CAPACITY]>,
    used: AtomicUsize,
}

// SAFETY: successful reservations are disjoint and never reused.
unsafe impl Sync for Arena {}

// SAFETY: offset and alignment checks precede pointer arithmetic. A failed
// reservation returns null. No destructor accesses bytes after deallocation.
unsafe impl GlobalAlloc for Arena {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = self.bytes.get().cast::<u8>();
        let mut offset = 0;
        let reserved = self
            .used
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                let addr = (base as usize).checked_add(used)?;
                let mask = layout.align() - 1;
                offset = (addr.checked_add(mask)? & !mask) - base as usize;
                offset
                    .checked_add(layout.size())
                    .filter(|end| *end <= CAPACITY)
            });
        if reserved.is_err() {
            return core::ptr::null_mut();
        }
        // SAFETY: fetch_update reserved the complete aligned range above.
        unsafe { base.add(offset) }
    }

    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}

#[global_allocator]
static DISPLAY_ARENA: Arena = Arena {
    bytes: UnsafeCell::new([0; CAPACITY]),
    used: AtomicUsize::new(0),
};
