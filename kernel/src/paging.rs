//! 32-bit x86 2-level Paging (Page Directory + 4 KiB Page Tables).
//!
//! Identity-maps the first 16 MiB (`0x00000000..0x01000000`) covering BIOS/VGA,
//! kernel ELF, page tables, the 2 MiB kernel heap (`0x00400000..0x00600000`),
//! and the 4 MiB framebuffer backbuffer (`0x00800000..0x00C00000`), and exposes
//! `map_mmio_range` for high-address linear framebuffers (`0xE0000000` / `0xFD000000`).

use core::sync::atomic::{AtomicU32, Ordering};

use crate::io::{read_cr0, write_cr0, write_cr3};
use crate::memory::{self, PAGE_SIZE};

pub const PAGE_PRESENT: u32 = 1 << 0;
pub const PAGE_WRITABLE: u32 = 1 << 1;

pub const IDENTITY_MAP_MB: usize = 16;
const PAGE_TABLES_COUNT: usize = IDENTITY_MAP_MB / 4; // 4 MiB per page table

static KERNEL_CR3: AtomicU32 = AtomicU32::new(0);

/// Allocates a 4 KiB Page Directory and 4 Page Tables, identity-maps 0..16 MiB,
/// loads `CR3`, and enables paging (`CR0.PG = 1`). Returns the `CR3` physical address.
pub fn init() -> u32 {
    let pd_phys = memory::alloc_frame().expect("OOM allocating Page Directory");
    let pd = unsafe { core::slice::from_raw_parts_mut(pd_phys as *mut u32, 1024) };

    for dir_idx in 0..PAGE_TABLES_COUNT {
        let pt_phys = memory::alloc_frame().expect("OOM allocating Page Table");
        let pt = unsafe { core::slice::from_raw_parts_mut(pt_phys as *mut u32, 1024) };

        for tbl_idx in 0..1024 {
            let phys_addr = ((dir_idx * 1024 + tbl_idx) * PAGE_SIZE) as u32;
            pt[tbl_idx] = phys_addr | PAGE_PRESENT | PAGE_WRITABLE;
        }

        pd[dir_idx] = pt_phys | PAGE_PRESENT | PAGE_WRITABLE;
    }

    KERNEL_CR3.store(pd_phys, Ordering::Release);

    unsafe {
        write_cr3(pd_phys);
        let cr0 = read_cr0();
        write_cr0(cr0 | 0x8000_0000);
    }

    pd_phys
}

/// Identity-maps a high physical MMIO range `[phys_start .. phys_start + size)`
/// (such as the VBE linear framebuffer) into the active Page Directory with
/// `PRESENT | WRITABLE` flags, allocating new Page Tables as needed.
pub fn map_mmio_range(phys_start: u32, size: u32) {
    if size == 0 {
        return;
    }
    let pd_phys = KERNEL_CR3.load(Ordering::Acquire);
    if pd_phys == 0 {
        return;
    }

    let page_mask = !(PAGE_SIZE as u32 - 1);
    let start_page = phys_start & page_mask;
    let end_addr = phys_start.saturating_add(size);
    let end_page = end_addr.saturating_add(PAGE_SIZE as u32 - 1) & page_mask;

    let pd = unsafe { core::slice::from_raw_parts_mut(pd_phys as *mut u32, 1024) };

    let mut addr = start_page;
    loop {
        let dir_idx = ((addr >> 22) & 0x3FF) as usize;
        let tbl_idx = ((addr >> 12) & 0x3FF) as usize;

        let pde = pd[dir_idx];
        let pt_phys = if (pde & PAGE_PRESENT) != 0 {
            pde & 0xFFFF_F000
        } else {
            let new_pt = memory::alloc_frame().expect("OOM allocating MMIO Page Table");
            pd[dir_idx] = new_pt | PAGE_PRESENT | PAGE_WRITABLE;
            new_pt
        };

        let pt = unsafe { core::slice::from_raw_parts_mut(pt_phys as *mut u32, 1024) };
        pt[tbl_idx] = addr | PAGE_PRESENT | PAGE_WRITABLE;

        let next = match addr.checked_add(PAGE_SIZE as u32) {
            Some(n) => n,
            None => break,
        };
        if next >= end_page {
            break;
        }
        addr = next;
    }

    // Flush TLB by reloading CR3
    unsafe {
        write_cr3(pd_phys);
    }
}
