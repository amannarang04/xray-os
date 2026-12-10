//! PS/2 Auxiliary Mouse Driver (IRQ 12 / 3-byte packet decoder).

use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::{cpu_relax, inb, outb, without_interrupts};

const PS2_DATA: u16 = 0x60;
const PS2_STATUS: u16 = 0x64;
const PS2_CMD: u16 = 0x64;

#[derive(Clone, Copy)]
pub struct MouseState {
    pub x: i32,
    pub y: i32,
    pub left_btn: bool,
    pub right_btn: bool,
}

static MOUSE_LOCK: AtomicBool = AtomicBool::new(false);
static mut MOUSE_STATE: MouseState = MouseState {
    x: 512,
    y: 384,
    left_btn: false,
    right_btn: false,
};
static mut MAX_X: i32 = 1024;
static mut MAX_Y: i32 = 768;
static mut PACKET_CYCLE: u8 = 0;
static mut PACKET_BYTES: [u8; 3] = [0; 3];

fn wait_write() -> bool {
    for _ in 0..100_000 {
        if unsafe { (inb(PS2_STATUS) & 0x02) == 0 } {
            return true;
        }
        cpu_relax();
    }
    false
}

fn wait_read() -> bool {
    for _ in 0..100_000 {
        if unsafe { (inb(PS2_STATUS) & 0x01) != 0 } {
            return true;
        }
        cpu_relax();
    }
    false
}

fn mouse_write(byte: u8) {
    if wait_write() {
        unsafe { outb(PS2_CMD, 0xD4) };
    }
    if wait_write() {
        unsafe { outb(PS2_DATA, byte) };
    }
}

fn mouse_read() -> u8 {
    if wait_read() {
        unsafe { inb(PS2_DATA) }
    } else {
        0
    }
}

/// Initializes the PS/2 auxiliary mouse port and enables IRQ 12 packet streaming.
pub fn init(screen_width: i32, screen_height: i32) {
    without_interrupts(|| {
        unsafe {
            MAX_X = screen_width.max(1);
            MAX_Y = screen_height.max(1);
            MOUSE_STATE = MouseState {
                x: MAX_X / 2,
                y: MAX_Y / 2,
                left_btn: false,
                right_btn: false,
            };
            PACKET_CYCLE = 0;

            // Drain any stale bytes in PS/2 output buffer
            for _ in 0..16 {
                if (inb(PS2_STATUS) & 0x01) != 0 {
                    let _ = inb(PS2_DATA);
                } else {
                    break;
                }
            }

            // Enable auxiliary PS/2 port (mouse)
            if wait_write() {
                outb(PS2_CMD, 0xA8);
            }

            // Read controller configuration byte, enable IRQ 12 (bit 1) & aux clock (clear bit 5)
            if wait_write() {
                outb(PS2_CMD, 0x20);
            }
            let status = if wait_read() { inb(PS2_DATA) } else { 0 };
            let new_status = (status | 0x02) & !0x20;
            if wait_write() {
                outb(PS2_CMD, 0x60);
            }
            if wait_write() {
                outb(PS2_DATA, new_status);
            }

            // Set defaults (0xF6) and enable data reporting (0xF4)
            mouse_write(0xF6);
            let _ = mouse_read();
            mouse_write(0xF4);
            let _ = mouse_read();
        }
    });
}

/// Processes a single byte received on PS/2 IRQ 12 (vector 44).
pub fn handle_irq_byte(byte: u8) {
    while MOUSE_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        cpu_relax();
    }

    unsafe {
        let cycle = PACKET_CYCLE;
        if cycle == 0 {
            // Bit 3 must always be 1 in byte 0 of a valid PS/2 mouse packet
            if (byte & 0x08) != 0 {
                PACKET_BYTES[0] = byte;
                PACKET_CYCLE = 1;
            }
        } else if cycle == 1 {
            PACKET_BYTES[1] = byte;
            PACKET_CYCLE = 2;
        } else {
            PACKET_BYTES[2] = byte;
            PACKET_CYCLE = 0;

            let flags = PACKET_BYTES[0];
            // Discard packet if X/Y overflow occurred
            if (flags & 0xC0) == 0 {
                let raw_x = PACKET_BYTES[1] as i32;
                let raw_y = PACKET_BYTES[2] as i32;
                let dx = if (flags & 0x10) != 0 { raw_x - 256 } else { raw_x };
                let dy = if (flags & 0x20) != 0 { raw_y - 256 } else { raw_y };

                let max_x = MAX_X;
                let max_y = MAX_Y;
                MOUSE_STATE.x = (MOUSE_STATE.x + dx).clamp(0, max_x - 1);
                // PS/2 Y-axis is upward positive; screen coordinates are downward positive
                MOUSE_STATE.y = (MOUSE_STATE.y - dy).clamp(0, max_y - 1);
                MOUSE_STATE.left_btn = (flags & 0x01) != 0;
                MOUSE_STATE.right_btn = (flags & 0x02) != 0;
            }
        }
    }

    MOUSE_LOCK.store(false, Ordering::Release);
}

/// Returns an atomic snapshot of the current mouse cursor position and button states.
pub fn state() -> MouseState {
    without_interrupts(|| {
        while MOUSE_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            cpu_relax();
        }
        let s = unsafe { *core::ptr::addr_of!(MOUSE_STATE) };
        MOUSE_LOCK.store(false, Ordering::Release);
        s
    })
}
