//! 8259A Programmable Interrupt Controller (PIC) remapping & PIT 100 Hz timer setup.

use crate::io::{inb, io_wait, outb};

const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;

const PIC_EOI: u8 = 0x20;
const ICW1_INIT: u8 = 0x10;
const ICW1_ICW4: u8 = 0x01;
const ICW4_8086: u8 = 0x01;

pub const PIC1_OFFSET: u8 = 32;
pub const PIC2_OFFSET: u8 = 40;

const PIT_FREQ_HZ: u32 = 1_193_182;

/// Remaps Master PIC to vectors 32..39 and Slave PIC to vectors 40..47.
/// Unmasks IRQ 0 (PIT Timer) and IRQ 1 (PS/2 Keyboard) only.
pub fn init() {
    unsafe {
        // Begin initialization sequence (cascade mode, ICW4 expected)
        outb(PIC1_CMD, ICW1_INIT | ICW1_ICW4);
        io_wait();
        outb(PIC2_CMD, ICW1_INIT | ICW1_ICW4);
        io_wait();

        // ICW2: Vector offsets
        outb(PIC1_DATA, PIC1_OFFSET);
        io_wait();
        outb(PIC2_DATA, PIC2_OFFSET);
        io_wait();

        // ICW3: Cascade wiring (IRQ2 on master, slave ID 2)
        outb(PIC1_DATA, 0x04);
        io_wait();
        outb(PIC2_DATA, 0x02);
        io_wait();

        // ICW4: 8086/88 mode
        outb(PIC1_DATA, ICW4_8086);
        io_wait();
        outb(PIC2_DATA, ICW4_8086);
        io_wait();

        // Mask all IRQs except IRQ0 (timer), IRQ1 (keyboard), and IRQ2 (slave cascade) on Master PIC
        // and unmask IRQ12 (bit 4 on Slave PIC) for the PS/2 mouse.
        outb(PIC1_DATA, 0xF8);
        outb(PIC2_DATA, 0xEF);

        // Drain any stale byte sitting in the PS/2 keyboard output buffer
        if (inb(0x64) & 0x01) != 0 {
            let _ = inb(0x60);
        }
    }
}

/// Configures PIT Channel 0 to generate periodic IRQ 0 interrupts at `hz` Hz.
pub fn init_pit(hz: u32) {
    let divisor = (PIT_FREQ_HZ / hz).clamp(1, 65535) as u16;
    unsafe {
        // Channel 0, lobyte/hibyte access, mode 3 (square wave), binary
        outb(0x43, 0x36);
        outb(0x40, (divisor & 0xFF) as u8);
        outb(0x40, ((divisor >> 8) & 0xFF) as u8);
    }
}

/// Sends End-Of-Interrupt (EOI) to the 8259 PIC for the given IRQ number (`0..15`).
#[inline]
pub fn send_eoi(irq: u8) {
    unsafe {
        if irq >= 8 {
            outb(PIC2_CMD, PIC_EOI);
        }
        outb(PIC1_CMD, PIC_EOI);
    }
}
