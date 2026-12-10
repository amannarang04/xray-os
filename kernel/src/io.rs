//! Low-level 32-bit x86 port I/O, CPU control, and hardware timing primitives.
//!
//! Strictly targets i686 (32-bit x86) without SSE, AVX, or 64-bit registers.

use core::arch::asm;

/// Writes a single byte (`u8`) to the specified 16-bit I/O port.
#[inline]
pub unsafe fn outb(port: u16, val: u8) {
    asm!(
        "out dx, al",
        in("dx") port,
        in("al") val,
        options(nomem, nostack, preserves_flags)
    );
}

/// Reads a single byte (`u8`) from the specified 16-bit I/O port.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    asm!(
        "in al, dx",
        in("dx") port,
        out("al") val,
        options(nomem, nostack, preserves_flags)
    );
    val
}

/// Writes a 16-bit word (`u16`) to the specified I/O port.
#[inline]
pub unsafe fn outw(port: u16, val: u16) {
    asm!(
        "out dx, ax",
        in("dx") port,
        in("ax") val,
        options(nomem, nostack, preserves_flags)
    );
}

/// Reads a 16-bit word (`u16`) from the specified I/O port.
#[inline]
pub unsafe fn inw(port: u16) -> u16 {
    let val: u16;
    asm!(
        "in ax, dx",
        in("dx") port,
        out("ax") val,
        options(nomem, nostack, preserves_flags)
    );
    val
}

/// Issues a short ~1 microsecond I/O delay by writing to legacy POST port `0x80`.
#[inline]
pub unsafe fn io_wait() {
    outb(0x80, 0);
}

/// Disables maskable hardware interrupts (`CLI`).
#[inline]
pub fn cli() {
    unsafe {
        asm!("cli", options(nomem, nostack));
    }
}

/// Enables maskable hardware interrupts (`STI`).
#[inline]
pub fn sti() {
    unsafe {
        asm!("sti", options(nomem, nostack));
    }
}

/// Reads the 32-bit `EFLAGS` register.
#[inline]
pub fn read_eflags() -> u32 {
    let flags: u32;
    unsafe {
        asm!(
            "pushfd",
            "pop {0}",
            out(reg) flags,
            options(nomem, preserves_flags)
        );
    }
    flags
}

/// Returns `true` if hardware interrupts (IF bit 9 in `EFLAGS`) are enabled.
#[inline]
pub fn interrupts_enabled() -> bool {
    (read_eflags() & (1 << 9)) != 0
}

/// Executes `f` with interrupts disabled, restoring the previous IF state afterward.
#[inline]
pub fn without_interrupts<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    let was_enabled = interrupts_enabled();
    if was_enabled {
        cli();
    }
    let res = f();
    if was_enabled {
        sti();
    }
    res
}

/// Halts the CPU until the next interrupt (`HLT`).
#[inline]
pub fn hlt() {
    unsafe {
        asm!("hlt", options(nomem, nostack, preserves_flags));
    }
}

/// Emits a `PAUSE` hint for spin-wait loops.
#[inline]
pub fn cpu_relax() {
    unsafe {
        asm!("pause", options(nomem, nostack, preserves_flags));
    }
}

/// Reads `CR0`.
#[inline]
pub fn read_cr0() -> u32 {
    let val: u32;
    unsafe {
        asm!("mov {0}, cr0", out(reg) val, options(nomem, nostack, preserves_flags));
    }
    val
}

/// Writes `CR0`.
#[inline]
pub unsafe fn write_cr0(val: u32) {
    asm!("mov cr0, {0}", in(reg) val, options(nomem, nostack, preserves_flags));
}

/// Reads `CR2` (page fault linear address).
#[inline]
pub fn read_cr2() -> u32 {
    let val: u32;
    unsafe {
        asm!("mov {0}, cr2", out(reg) val, options(nomem, nostack, preserves_flags));
    }
    val
}

/// Reads `CR3` (page directory physical base).
#[inline]
pub fn read_cr3() -> u32 {
    let val: u32;
    unsafe {
        asm!("mov {0}, cr3", out(reg) val, options(nomem, nostack, preserves_flags));
    }
    val
}

/// Writes `CR3` (loads page directory physical base and flushes TLB).
#[inline]
pub unsafe fn write_cr3(val: u32) {
    asm!("mov cr3, {0}", in(reg) val, options(nostack, preserves_flags));
}

/// Reads the 64-bit Time-Stamp Counter (`RDTSC`) into `(EDX:EAX)`.
#[inline]
pub fn read_tsc() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!(
            "rdtsc",
            out("eax") lo,
            out("edx") hi,
            options(nomem, nostack, preserves_flags)
        );
    }
    ((hi as u64) << 32) | (lo as u64)
}

/// Result of a 32-bit `CPUID` instruction.
#[derive(Debug, Clone, Copy)]
pub struct CpuidResult {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

/// Checks whether the CPU supports the `CPUID` instruction (EFLAGS bit 21).
pub fn cpuid_supported() -> bool {
    let before: u32;
    let after: u32;
    unsafe {
        asm!(
            "pushfd",
            "pop {before}",
            "mov {tmp}, {before}",
            "xor {tmp}, 0x200000",
            "push {tmp}",
            "popfd",
            "pushfd",
            "pop {after}",
            "push {before}",
            "popfd",
            before = out(reg) before,
            tmp = out(reg) _,
            after = out(reg) after,
            options(preserves_flags)
        );
    }
    ((before ^ after) & 0x200000) != 0
}

/// Executes `CPUID` with the given `leaf` (`EAX`) and `subleaf` (`ECX`).
pub fn cpuid(leaf: u32, subleaf: u32) -> CpuidResult {
    let res = core::arch::x86::__cpuid_count(leaf, subleaf);
    CpuidResult {
        eax: res.eax,
        ebx: res.ebx,
        ecx: res.ecx,
        edx: res.edx,
    }
}

/// Latches and reads the current 16-bit down-counter of PIT Channel 0 (1.193182 MHz).
#[inline]
pub fn read_pit_channel0() -> u16 {
    unsafe {
        outb(0x43, 0x00);
        let lo = inb(0x40) as u16;
        let hi = inb(0x40) as u16;
        (hi << 8) | lo
    }
}
