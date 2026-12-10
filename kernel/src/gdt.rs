//! Flat 32-bit Global Descriptor Table (GDT) for Ring 0 protected mode.

use core::arch::asm;

pub const KERNEL_CODE_SEL: u16 = 0x08;
pub const KERNEL_DATA_SEL: u16 = 0x10;

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct GdtEntry {
    limit_low: u16,
    base_low: u16,
    base_mid: u8,
    access: u8,
    granularity: u8,
    base_high: u8,
}

impl GdtEntry {
    const fn new(base: u32, limit: u32, access: u8, gran: u8) -> Self {
        Self {
            limit_low: (limit & 0xFFFF) as u16,
            base_low: (base & 0xFFFF) as u16,
            base_mid: ((base >> 16) & 0xFF) as u8,
            access,
            granularity: (((limit >> 16) & 0x0F) as u8) | (gran & 0xF0),
            base_high: ((base >> 24) & 0xFF) as u8,
        }
    }

    const fn null() -> Self {
        Self::new(0, 0, 0, 0)
    }
}

#[repr(C, packed)]
struct GdtPointer {
    limit: u16,
    base: u32,
}

#[repr(C, align(8))]
struct GdtTable([GdtEntry; 3]);

static GDT: GdtTable = GdtTable([
    GdtEntry::null(),                         // 0x00: Null descriptor
    GdtEntry::new(0, 0xFFFFF, 0x9A, 0xCF),    // 0x08: Kernel Code (Ring 0, 4 GiB, RX)
    GdtEntry::new(0, 0xFFFFF, 0x92, 0xCF),    // 0x10: Kernel Data (Ring 0, 4 GiB, RW)
]);

/// Loads the flat 32-bit GDT and reloads CS (`0x08`) and data/stack segments (`0x10`).
pub fn init() {
    let gdtr = GdtPointer {
        limit: (core::mem::size_of::<GdtTable>() - 1) as u16,
        base: core::ptr::addr_of!(GDT) as u32,
    };

    unsafe {
        asm!(
            "lgdt ({0})",
            "mov $0x10, %ax",
            "mov %ax, %ds",
            "mov %ax, %es",
            "mov %ax, %fs",
            "mov %ax, %gs",
            "mov %ax, %ss",
            "ljmp $0x08, $2f",
            "2:",
            in(reg) &gdtr,
            out("ax") _,
            options(att_syntax, nostack, preserves_flags)
        );
    }
}
