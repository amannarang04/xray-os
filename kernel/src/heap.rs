//! Kernel Heap (`0x00400000..0x00600000`, 2 MiB) using a coalescing free-list `GlobalAlloc`.

use alloc::alloc::{alloc, dealloc, GlobalAlloc, Layout};
use core::fmt::Write;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::{cpu_relax, without_interrupts};

pub const HEAP_START: usize = 0x0040_0000;
pub const HEAP_SIZE: usize = 2 * 1024 * 1024; // 2 MiB (ends at 0x00600000)
pub const HEAP_END: usize = HEAP_START + HEAP_SIZE;

const MIN_BLOCK_SIZE: usize = 16;

#[repr(C)]
struct FreeNode {
    size: usize,
    next: *mut FreeNode,
}

pub struct LinkedListHeap {
    lock: AtomicBool,
    head: *mut FreeNode,
    initialized: bool,
}

unsafe impl Sync for LinkedListHeap {}

impl LinkedListHeap {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            head: null_mut(),
            initialized: false,
        }
    }

    fn acquire<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&mut LinkedListHeapInner) -> R,
    {
        without_interrupts(|| {
            while self
                .lock
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
            {
                cpu_relax();
            }
            let ptr = self as *const Self as *mut Self;
            let inner = unsafe {
                &mut LinkedListHeapInner {
                    head: &mut (*ptr).head,
                    initialized: &mut (*ptr).initialized,
                }
            };
            let res = f(inner);
            self.lock.store(false, Ordering::Release);
            res
        })
    }

    pub fn init(&self) {
        self.acquire(|inner| {
            if *inner.initialized {
                return;
            }
            unsafe {
                core::ptr::write_bytes(HEAP_START as *mut u8, 0, HEAP_SIZE);
                let node = HEAP_START as *mut FreeNode;
                (*node).size = HEAP_SIZE;
                (*node).next = null_mut();
                *inner.head = node;
            }
            *inner.initialized = true;
        });
    }
}

struct LinkedListHeapInner<'a> {
    head: &'a mut *mut FreeNode,
    initialized: &'a mut bool,
}

#[inline]
fn align_up(addr: usize, align: usize) -> usize {
    (addr + align - 1) & !(align - 1)
}

unsafe impl GlobalAlloc for LinkedListHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.acquire(|inner| {
            if !*inner.initialized {
                return null_mut();
            }

            let align = layout.align().max(MIN_BLOCK_SIZE);
            let req_size = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_BLOCK_SIZE);

            let mut prev: *mut FreeNode = null_mut();
            let mut curr: *mut FreeNode = *inner.head;

            while !curr.is_null() {
                let curr_addr = curr as usize;
                let curr_size = (*curr).size;
                let curr_next = (*curr).next;

                let mut alloc_start = align_up(curr_addr, align);
                let mut front_pad = alloc_start - curr_addr;
                if front_pad > 0 && front_pad < MIN_BLOCK_SIZE {
                    alloc_start = align_up(curr_addr + MIN_BLOCK_SIZE, align);
                    front_pad = alloc_start - curr_addr;
                }

                let alloc_end = match alloc_start.checked_add(req_size) {
                    Some(end) => end,
                    None => return null_mut(),
                };
                let curr_end = curr_addr + curr_size;

                if alloc_end <= curr_end {
                    let back_pad = curr_end - alloc_end;

                    // Remove `curr` from list, keeping optional front/back fragments
                    let mut replacement = curr_next;

                    if back_pad >= MIN_BLOCK_SIZE {
                        let back_node = alloc_end as *mut FreeNode;
                        (*back_node).size = back_pad;
                        (*back_node).next = replacement;
                        replacement = back_node;
                    }

                    if front_pad >= MIN_BLOCK_SIZE {
                        let front_node = curr_addr as *mut FreeNode;
                        (*front_node).size = front_pad;
                        (*front_node).next = replacement;
                        replacement = front_node;
                    }

                    if prev.is_null() {
                        *inner.head = replacement;
                    } else {
                        (*prev).next = replacement;
                    }

                    return alloc_start as *mut u8;
                }

                prev = curr;
                curr = curr_next;
            }

            null_mut()
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() {
            return;
        }
        let free_addr = ptr as usize;
        let free_size = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_BLOCK_SIZE);

        self.acquire(|inner| {
            let new_node = free_addr as *mut FreeNode;
            (*new_node).size = free_size;

            // Insert sorted by address to enable immediate coalescing
            let mut prev: *mut FreeNode = null_mut();
            let mut curr: *mut FreeNode = *inner.head;
            while !curr.is_null() && (curr as usize) < free_addr {
                prev = curr;
                curr = (*curr).next;
            }

            (*new_node).next = curr;
            if prev.is_null() {
                *inner.head = new_node;
            } else {
                (*prev).next = new_node;
            }

            // Coalesce with next node if contiguous
            if !curr.is_null() && free_addr + (*new_node).size == curr as usize {
                (*new_node).size += (*curr).size;
                (*new_node).next = (*curr).next;
            }

            // Coalesce with prev node if contiguous
            if !prev.is_null() && (prev as usize) + (*prev).size == free_addr {
                (*prev).size += (*new_node).size;
                (*prev).next = (*new_node).next;
            }
        });
    }
}

#[global_allocator]
pub static ALLOCATOR: LinkedListHeap = LinkedListHeap::new();

#[alloc_error_handler]
fn alloc_error(layout: Layout) -> ! {
    panic!(
        "Kernel heap OOM (size={}, align={})",
        layout.size(),
        layout.align()
    );
}

pub fn init() {
    ALLOCATOR.init();
}

// ---------------------------------------------------------------------------
// Interactive allocation tracker for `alloc <kb>` / `free <id>` commands
// ---------------------------------------------------------------------------

const MAX_TRACKED_ALLOCS: usize = 64;
const TRACKED_ALIGN: usize = 16;

#[derive(Clone, Copy)]
struct TrackedEntry {
    id: u32,
    addr: u32,
    size: usize,
    active: bool,
}

impl TrackedEntry {
    const fn empty() -> Self {
        Self {
            id: 0,
            addr: 0,
            size: 0,
            active: false,
        }
    }
}

static mut TRACKED_ALLOCS: [TrackedEntry; MAX_TRACKED_ALLOCS] =
    [TrackedEntry::empty(); MAX_TRACKED_ALLOCS];
static mut NEXT_ALLOC_ID: u32 = 1;

/// Allocates `kb` KiB via the global kernel heap, writes a recognizable
/// `0xDEADBEEF` + ASCII tag pattern into the region, and returns `(id, addr, size)`.
pub fn alloc_tracked(kb: usize) -> Result<(u32, u32, usize), &'static str> {
    if kb == 0 || kb > 1024 {
        return Err("Size must be between 1 and 1024 KiB");
    }
    let size = kb * 1024;
    let layout = Layout::from_size_align(size, TRACKED_ALIGN).map_err(|_| "Invalid layout")?;

    let ptr = unsafe { alloc(layout) };
    if ptr.is_null() {
        return Err("Kernel heap out of memory");
    }

    let slot_res = without_interrupts(|| unsafe {
        let table = &mut *core::ptr::addr_of_mut!(TRACKED_ALLOCS);
        let slot_idx = match table.iter().position(|e| !e.active) {
            Some(i) => i,
            None => return Err("Tracked allocation table full (max 64)"),
        };
        let id = NEXT_ALLOC_ID;
        NEXT_ALLOC_ID = NEXT_ALLOC_ID.wrapping_add(1);
        table[slot_idx] = TrackedEntry {
            id,
            addr: ptr as u32,
            size,
            active: true,
        };
        Ok(id)
    });

    let id = match slot_res {
        Ok(id) => id,
        Err(err) => {
            unsafe { dealloc(ptr, layout) };
            return Err(err);
        }
    };

    // Fill allocated memory with 0xDEADBEEF pattern + ASCII tag in first 32 bytes
    unsafe {
        let words = core::slice::from_raw_parts_mut(ptr as *mut u32, size / 4);
        for w in words.iter_mut() {
            *w = 0xEFBE_ADDE; // 0xDE, 0xAD, 0xBE, 0xEF in little-endian memory bytes
        }

        struct TagBuf {
            buf: [u8; 32],
            len: usize,
        }
        impl Write for TagBuf {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                for b in s.bytes() {
                    if self.len < self.buf.len() {
                        self.buf[self.len] = b;
                        self.len += 1;
                    }
                }
                Ok(())
            }
        }
        let mut tag = TagBuf {
            buf: [b' '; 32],
            len: 0,
        };
        let _ = write!(tag, "XRAY-HEAP-#{} ({}K)", id, kb);
        core::ptr::copy_nonoverlapping(tag.buf.as_ptr(), ptr, tag.len.min(size));
    }

    Ok((id, ptr as u32, size))
}

/// Frees a tracked allocation by ID (zeroes its bytes first for Hex Memory Diff visibility).
pub fn free_tracked(id: u32) -> Result<(u32, u32, usize), &'static str> {
    let entry = without_interrupts(|| unsafe {
        let table = &mut *core::ptr::addr_of_mut!(TRACKED_ALLOCS);
        let found = table.iter_mut().find(|e| e.active && e.id == id);
        match found {
            Some(slot) => {
                let copy = *slot;
                slot.active = false;
                Some(copy)
            }
            None => None,
        }
    })
    .ok_or("Allocation ID not found or already freed")?;

    let layout =
        Layout::from_size_align(entry.size, TRACKED_ALIGN).map_err(|_| "Invalid layout")?;
    unsafe {
        core::ptr::write_bytes(entry.addr as *mut u8, 0, entry.size);
        dealloc(entry.addr as *mut u8, layout);
    }

    Ok((entry.id, entry.addr, entry.size))
}

/// Returns the most recently allocated active ID, if any.
pub fn last_active_id() -> Option<u32> {
    without_interrupts(|| unsafe {
        let table = &*core::ptr::addr_of!(TRACKED_ALLOCS);
        table
            .iter()
            .filter(|e| e.active)
            .max_by_key(|e| e.id)
            .map(|e| e.id)
    })
}

/// Returns `(active_alloc_count, active_allocated_bytes)`.
pub fn stats() -> (usize, usize) {
    without_interrupts(|| unsafe {
        let table = &*core::ptr::addr_of!(TRACKED_ALLOCS);
        let mut count = 0usize;
        let mut bytes = 0usize;
        for entry in table.iter() {
            if entry.active {
                count += 1;
                bytes += entry.size;
            }
        }
        (count, bytes)
    })
}
