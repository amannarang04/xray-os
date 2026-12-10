//! 4 KiB Physical Frame Bitmap Allocator initialized from the Multiboot2 memory map.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::{cpu_relax, without_interrupts};

pub const PAGE_SIZE: usize = 4096;

// Track up to 128 MiB of physical RAM (32,768 frames * 4 KiB)
const MAX_FRAMES: usize = 32768;
const BITMAP_WORDS: usize = MAX_FRAMES / 32;

static ALLOC_LOCK: AtomicBool = AtomicBool::new(false);
static mut FRAME_BITMAP: [u32; BITMAP_WORDS] = [0xFFFF_FFFF; BITMAP_WORDS];
static mut TOTAL_USABLE_FRAMES: usize = 0;
static mut FREE_FRAMES: usize = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Mb2MmapEntry {
    base_addr: u64,
    length: u64,
    kind: u32,
    reserved: u32,
}

#[inline]
fn set_bit(bitmap: &mut [u32; BITMAP_WORDS], frame: usize) {
    if frame < MAX_FRAMES {
        bitmap[frame / 32] |= 1u32 << (frame % 32);
    }
}

#[inline]
fn clear_bit(bitmap: &mut [u32; BITMAP_WORDS], frame: usize) {
    if frame < MAX_FRAMES {
        bitmap[frame / 32] &= !(1u32 << (frame % 32));
    }
}

#[inline]
fn is_bit_set(bitmap: &[u32; BITMAP_WORDS], frame: usize) -> bool {
    if frame >= MAX_FRAMES {
        return true;
    }
    (bitmap[frame / 32] & (1u32 << (frame % 32))) != 0
}

fn mark_region_free(bitmap: &mut [u32; BITMAP_WORDS], start: u64, len: u64) {
    let end = start.saturating_add(len);
    let max_bytes = (MAX_FRAMES * PAGE_SIZE) as u64;
    let clamped_start = start.min(max_bytes);
    let clamped_end = end.min(max_bytes);
    if clamped_end <= clamped_start {
        return;
    }

    let first_frame = ((clamped_start + PAGE_SIZE as u64 - 1) / PAGE_SIZE as u64) as usize;
    let last_frame = (clamped_end / PAGE_SIZE as u64) as usize;
    for frame in first_frame..last_frame {
        if is_bit_set(bitmap, frame) {
            clear_bit(bitmap, frame);
            unsafe {
                TOTAL_USABLE_FRAMES += 1;
                FREE_FRAMES += 1;
            }
        }
    }
}

fn mark_region_reserved(bitmap: &mut [u32; BITMAP_WORDS], start: u32, end: u32) {
    if end <= start {
        return;
    }
    let first_frame = (start as usize) / PAGE_SIZE;
    let last_frame = ((end as usize) + PAGE_SIZE - 1) / PAGE_SIZE;
    for frame in first_frame..last_frame.min(MAX_FRAMES) {
        if !is_bit_set(bitmap, frame) {
            set_bit(bitmap, frame);
            unsafe {
                FREE_FRAMES = FREE_FRAMES.saturating_sub(1);
            }
        }
    }
}

/// Initializes the physical frame allocator from the Multiboot2 memory map,
/// reserving low memory through `_kernel_end`, MBI, kernel heap, and framebuffer backbuffer.
pub fn init(
    mbi_addr: u32,
    kernel_end: u32,
    mmap_ptr: usize,
    mmap_len: usize,
    mmap_entry_size: usize,
    heap_start: u32,
    heap_end: u32,
    backbuffer_start: u32,
    backbuffer_end: u32,
) {
    without_interrupts(|| {
        unsafe {
            let bitmap = &mut *core::ptr::addr_of_mut!(FRAME_BITMAP);
            for word in bitmap.iter_mut() {
                *word = 0xFFFF_FFFF;
            }
            TOTAL_USABLE_FRAMES = 0;
            FREE_FRAMES = 0;

            if mmap_ptr != 0 && mmap_entry_size >= 20 {
                for i in 0..mmap_len {
                    let entry = core::ptr::read_unaligned(
                        (mmap_ptr + i * mmap_entry_size) as *const Mb2MmapEntry,
                    );
                    if entry.kind == 1 {
                        mark_region_free(bitmap, entry.base_addr, entry.length);
                    }
                }
            } else {
                // Fallback if memory map tag was absent: assume 1..32 MiB usable
                mark_region_free(bitmap, 0x0010_0000, 31 * 1024 * 1024);
            }

            // Reserve 0x00000000 .. _kernel_end (BIOS, IVT, VGA, GRUB, kernel image)
            mark_region_reserved(bitmap, 0, kernel_end);

            // Reserve Multiboot2 Boot Information structure
            if mbi_addr != 0 {
                let total_size = core::ptr::read_volatile(mbi_addr as *const u32);
                if total_size > 0 && total_size < 1024 * 1024 {
                    mark_region_reserved(bitmap, mbi_addr, mbi_addr.saturating_add(total_size));
                }
            }

            // Reserve the 2 MiB kernel heap region and 4 MiB backbuffer region
            mark_region_reserved(bitmap, heap_start, heap_end);
            mark_region_reserved(bitmap, backbuffer_start, backbuffer_end);
        }
    });
}

/// Allocates a single 4 KiB-aligned physical frame, zeroes it, and returns its physical address.
pub fn alloc_frame() -> Option<u32> {
    without_interrupts(|| {
        while ALLOC_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            cpu_relax();
        }

        let result = unsafe {
            let bitmap = &mut *core::ptr::addr_of_mut!(FRAME_BITMAP);
            let mut found: Option<u32> = None;
            // Start searching above 1 MiB (frame 256)
            for word_idx in (256 / 32)..BITMAP_WORDS {
                let word = bitmap[word_idx];
                if word != 0xFFFF_FFFF {
                    let bit = (!word).trailing_zeros() as usize;
                    let frame = word_idx * 32 + bit;
                    if frame < MAX_FRAMES {
                        set_bit(bitmap, frame);
                        FREE_FRAMES = FREE_FRAMES.saturating_sub(1);
                        let phys = (frame * PAGE_SIZE) as u32;
                        core::ptr::write_bytes(phys as *mut u8, 0, PAGE_SIZE);
                        found = Some(phys);
                        break;
                    }
                }
            }
            found
        };

        ALLOC_LOCK.store(false, Ordering::Release);
        result
    })
}

/// Frees a previously allocated 4 KiB-aligned physical frame.
#[allow(dead_code)]
pub fn free_frame(phys_addr: u32) {
    if (phys_addr as usize) % PAGE_SIZE != 0 {
        return;
    }
    let frame = (phys_addr as usize) / PAGE_SIZE;
    if frame >= MAX_FRAMES {
        return;
    }
    without_interrupts(|| {
        while ALLOC_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            cpu_relax();
        }
        unsafe {
            let bitmap = &mut *core::ptr::addr_of_mut!(FRAME_BITMAP);
            if is_bit_set(bitmap, frame) {
                clear_bit(bitmap, frame);
                FREE_FRAMES += 1;
            }
        }
        ALLOC_LOCK.store(false, Ordering::Release);
    });
}

/// Returns `(free_frames, total_usable_frames)`.
pub fn stats() -> (usize, usize) {
    without_interrupts(|| unsafe { (FREE_FRAMES, TOTAL_USABLE_FRAMES) })
}
