//! 80x25 VGA Text Mode Buffer (`0xB8000`) + Graphical Terminal Cell Buffer.
//!
//! Before framebuffer initialization, writes to both `0xB8000` and the internal
//! terminal cell grid. Once `enable_framebuffer_mode()` is called, writes go
//! strictly to the internal terminal cell grid for rendering inside `wm.rs`.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::outb;

const VGA_BUFFER_ADDR: usize = 0xB8000;
pub const VGA_WIDTH: usize = 80;
pub const VGA_HEIGHT: usize = 25;

pub const TERM_COLS: usize = 72;
pub const TERM_ROWS: usize = 25;

/// Standard 4-bit VGA text mode color palette.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VgaColor {
    Black = 0,
    Blue = 1,
    Green = 2,
    Cyan = 3,
    Red = 4,
    Magenta = 5,
    Brown = 6,
    LightGray = 7,
    DarkGray = 8,
    LightBlue = 9,
    LightGreen = 10,
    LightCyan = 11,
    LightRed = 12,
    Pink = 13,
    Yellow = 14,
    White = 15,
}

impl VgaColor {
    /// Converts 4-bit VGA palette color to 32-bit RGB (`0x00RRGGBB`) for graphical terminal rendering.
    #[inline]
    pub const fn to_rgb(self) -> u32 {
        match self {
            VgaColor::Black => 0x0B0F17,
            VgaColor::Blue => 0x3B82F6,
            VgaColor::Green => 0x10B981,
            VgaColor::Cyan => 0x06B6D4,
            VgaColor::Red => 0xEF4444,
            VgaColor::Magenta => 0xA855F7,
            VgaColor::Brown => 0xF59E0B,
            VgaColor::LightGray => 0xCBD5E1,
            VgaColor::DarkGray => 0x64748B,
            VgaColor::LightBlue => 0x60A5FA,
            VgaColor::LightGreen => 0x34D399,
            VgaColor::LightCyan => 0x22D3EE,
            VgaColor::LightRed => 0xF87171,
            VgaColor::Pink => 0xF472B6,
            VgaColor::Yellow => 0xFBBF24,
            VgaColor::White => 0xF8FAFC,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ColorCode(u8);

impl ColorCode {
    pub const fn new(fg: VgaColor, bg: VgaColor) -> Self {
        Self(((bg as u8) << 4) | (fg as u8))
    }
}

#[derive(Clone, Copy)]
pub struct TermCell {
    pub ch: u8,
    pub fg: VgaColor,
}

impl TermCell {
    const fn blank() -> Self {
        Self {
            ch: b' ',
            fg: VgaColor::LightGray,
        }
    }
}

pub struct VgaConsole {
    row: usize,
    col: usize,
    fg: VgaColor,
    color: ColorCode,
    fb_mode: bool,
    term_row: usize,
    term_col: usize,
    term_cells: [[TermCell; TERM_COLS]; TERM_ROWS],
}

impl VgaConsole {
    const fn new() -> Self {
        Self {
            row: 1,
            col: 0,
            fg: VgaColor::LightGray,
            color: ColorCode::new(VgaColor::LightGray, VgaColor::Black),
            fb_mode: false,
            term_row: 0,
            term_col: 0,
            term_cells: [[TermCell::blank(); TERM_COLS]; TERM_ROWS],
        }
    }

    #[inline]
    fn cell_ptr(row: usize, col: usize) -> *mut u16 {
        let idx = row * VGA_WIDTH + col;
        unsafe { (VGA_BUFFER_ADDR as *mut u16).add(idx) }
    }

    #[inline]
    fn write_cell(&self, row: usize, col: usize, byte: u8, color: ColorCode) {
        if self.fb_mode {
            return;
        }
        let entry = ((color.0 as u16) << 8) | (byte as u16);
        unsafe {
            core::ptr::write_volatile(Self::cell_ptr(row, col), entry);
        }
    }

    #[inline]
    fn read_cell(&self, row: usize, col: usize) -> u16 {
        unsafe { core::ptr::read_volatile(Self::cell_ptr(row, col)) }
    }

    /// Clears rows 1..25 (and the graphical terminal buffer).
    pub fn clear(&mut self) {
        if !self.fb_mode {
            let blank_color = ColorCode::new(VgaColor::LightGray, VgaColor::Black);
            for r in 1..VGA_HEIGHT {
                for c in 0..VGA_WIDTH {
                    self.write_cell(r, c, b' ', blank_color);
                }
            }
            self.row = 1;
            self.col = 0;
            self.update_hw_cursor();
        }

        for r in 0..TERM_ROWS {
            for c in 0..TERM_COLS {
                self.term_cells[r][c] = TermCell::blank();
            }
        }
        self.term_row = 0;
        self.term_col = 0;
    }

    /// Renders the pinned top status banner on row 0 (legacy text mode only).
    pub fn draw_banner(&self, title: &str) {
        if self.fb_mode {
            return;
        }
        let banner_color = ColorCode::new(VgaColor::Black, VgaColor::Cyan);
        let bytes = title.as_bytes();
        for c in 0..VGA_WIDTH {
            let ch = if c < bytes.len() { bytes[c] } else { b' ' };
            self.write_cell(0, c, ch, banner_color);
        }
    }

    pub fn set_color(&mut self, fg: VgaColor, bg: VgaColor) {
        self.fg = fg;
        self.color = ColorCode::new(fg, bg);
    }

    fn scroll(&mut self) {
        if self.fb_mode {
            return;
        }
        for r in 2..VGA_HEIGHT {
            for c in 0..VGA_WIDTH {
                let cell = self.read_cell(r, c);
                unsafe {
                    core::ptr::write_volatile(Self::cell_ptr(r - 1, c), cell);
                }
            }
        }
        let blank = ColorCode::new(VgaColor::LightGray, VgaColor::Black);
        for c in 0..VGA_WIDTH {
            self.write_cell(VGA_HEIGHT - 1, c, b' ', blank);
        }
        self.row = VGA_HEIGHT - 1;
        self.col = 0;
    }

    fn term_scroll(&mut self) {
        for r in 1..TERM_ROWS {
            self.term_cells[r - 1] = self.term_cells[r];
        }
        self.term_cells[TERM_ROWS - 1] = [TermCell::blank(); TERM_COLS];
        self.term_row = TERM_ROWS - 1;
        self.term_col = 0;
    }

    fn term_new_line(&mut self) {
        if self.term_row + 1 >= TERM_ROWS {
            self.term_scroll();
        } else {
            self.term_row += 1;
            self.term_col = 0;
        }
    }

    fn term_write_byte(&mut self, byte: u8) {
        match byte {
            b'\n' => self.term_new_line(),
            b'\r' => self.term_col = 0,
            0x08 => {
                if self.term_col > 0 {
                    self.term_col -= 1;
                    self.term_cells[self.term_row][self.term_col] = TermCell::blank();
                }
            }
            byte => {
                if self.term_col >= TERM_COLS {
                    self.term_new_line();
                }
                let printable = if (0x20..=0x7E).contains(&byte) {
                    byte
                } else {
                    b'?'
                };
                self.term_cells[self.term_row][self.term_col] = TermCell {
                    ch: printable,
                    fg: self.fg,
                };
                self.term_col += 1;
            }
        }
    }

    pub fn write_byte(&mut self, byte: u8) {
        self.term_write_byte(byte);
        if self.fb_mode {
            return;
        }

        match byte {
            b'\n' => {
                self.new_line();
            }
            b'\r' => {
                self.col = 0;
            }
            0x08 => {
                if self.col > 0 {
                    self.col -= 1;
                    self.write_cell(self.row, self.col, b' ', self.color);
                }
            }
            byte => {
                if self.col >= VGA_WIDTH {
                    self.new_line();
                }
                let printable = if (0x20..=0x7E).contains(&byte) {
                    byte
                } else {
                    b'?'
                };
                self.write_cell(self.row, self.col, printable, self.color);
                self.col += 1;
            }
        }
        self.update_hw_cursor();
    }

    fn new_line(&mut self) {
        if self.row + 1 >= VGA_HEIGHT {
            self.scroll();
        } else {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn write_str_raw(&mut self, s: &str) {
        for b in s.bytes() {
            self.write_byte(b);
        }
    }

    fn update_hw_cursor(&self) {
        if self.fb_mode {
            return;
        }
        let pos = (self.row * VGA_WIDTH + self.col) as u16;
        unsafe {
            outb(0x3D4, 0x0F);
            outb(0x3D5, (pos & 0xFF) as u8);
            outb(0x3D4, 0x0E);
            outb(0x3D5, ((pos >> 8) & 0xFF) as u8);
        }
    }
}

impl fmt::Write for VgaConsole {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.write_str_raw(s);
        Ok(())
    }
}

static VGA_LOCK: AtomicBool = AtomicBool::new(false);
static mut VGA_CONSOLE: VgaConsole = VgaConsole::new();

/// Acquires the VGA console lock with interrupts masked and invokes `f` with a mutable console handle.
pub fn with_vga<F, R>(f: F) -> R
where
    F: FnOnce(&mut VgaConsole) -> R,
{
    crate::io::without_interrupts(|| {
        while VGA_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            crate::io::cpu_relax();
        }
        let res = unsafe { f(&mut *core::ptr::addr_of_mut!(VGA_CONSOLE)) };
        VGA_LOCK.store(false, Ordering::Release);
        res
    })
}

/// Switches output from legacy `0xB8000` VGA text memory to the graphical compositor terminal buffer.
pub fn enable_framebuffer_mode() {
    with_vga(|vga| {
        vga.fb_mode = true;
    });
}

/// Reads the graphical terminal cell buffer and cursor position for rendering inside `wm.rs`.
pub fn with_terminal_snapshot<F, R>(f: F) -> R
where
    F: FnOnce(&[[TermCell; TERM_COLS]; TERM_ROWS], usize, usize) -> R,
{
    with_vga(|vga| f(&vga.term_cells, vga.term_row, vga.term_col))
}

/// Initializes the VGA console, clearing the screen and rendering the Phase 1/3 banner.
pub fn init() {
    with_vga(|vga| {
        vga.draw_banner(" X-RAY OS | i686 Bare-Metal | Multiboot2 | COM1 115200 8N1 Telemetry ");
        vga.clear();
        vga.set_color(VgaColor::LightCyan, VgaColor::Black);
    });
}

#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    with_vga(|vga| {
        let _ = vga.write_fmt(args);
    });
}

#[macro_export]
macro_rules! vga_print {
    ($($arg:tt)*) => ($crate::vga::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! vga_println {
    () => ($crate::vga_print!("\n"));
    ($($arg:tt)*) => ($crate::vga_print!("{}\n", format_args!($($arg)*)));
}
