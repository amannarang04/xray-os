//! Desktop & Draggable Window Compositor for Phase 3 (`1024x768x32`).

use core::fmt::Write;

use crate::gfx::Framebuffer;
use crate::heap;
use crate::idt::{self, RegisterSnapshot};
use crate::mouse::{self, MouseState};
use crate::torus::TorusRenderer;
use crate::vga::{self, TERM_COLS, TERM_ROWS};

const TASKBAR_HEIGHT: i32 = 28;
const TITLEBAR_HEIGHT: i32 = 26;

const BG_OBSIDIAN: u32 = 0x090B10;
const BG_DOT_GRID: u32 = 0x141A24;
const TITLEBAR_BG: u32 = 0x111827;
const TITLEBAR_ACTIVE: u32 = 0x162033;
const WIN_BORDER: u32 = 0x1F2937;
const WIN_BORDER_ACTIVE: u32 = 0x22D3EE;
const WIN_BODY_BG: u32 = 0x080B11;
const TASKBAR_BG: u32 = 0x0B0F17;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowKind {
    Torus3D,
    Terminal,
}

#[derive(Clone, Copy)]
struct Window {
    kind: WindowKind,
    title: &'static str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

pub struct DesktopCompositor {
    windows: [Window; 2],
    z_order: [usize; 2], // Back-to-front window indices
    dragging_idx: Option<usize>,
    drag_offset_x: i32,
    drag_offset_y: i32,
    prev_left_btn: bool,
    torus: TorusRenderer,
}

impl DesktopCompositor {
    pub fn new() -> Self {
        Self {
            windows: [
                Window {
                    kind: WindowKind::Torus3D,
                    title: "Torus3D // Software Rasterizer (Pure Rust)",
                    x: 48,
                    y: 48,
                    w: 460,
                    h: 360,
                },
                Window {
                    kind: WindowKind::Terminal,
                    title: "Terminal (Shell)",
                    x: 360,
                    y: 310,
                    w: 600,
                    h: 390,
                },
            ],
            // Start with Terminal on top (front = index 1)
            z_order: [0, 1],
            dragging_idx: None,
            drag_offset_x: 0,
            drag_offset_y: 0,
            prev_left_btn: false,
            torus: TorusRenderer::new(),
        }
    }

    fn bring_to_front(&mut self, win_idx: usize) {
        if self.z_order[1] != win_idx {
            let other = self.z_order[1];
            self.z_order[0] = other;
            self.z_order[1] = win_idx;
        }
    }

    fn handle_mouse(&mut self, mouse: MouseState, screen_w: i32, screen_h: i32) {
        let max_y = screen_h - TASKBAR_HEIGHT;

        if mouse.left_btn && !self.prev_left_btn {
            // Check taskbar window buttons first
            if mouse.y >= max_y {
                if (96..196).contains(&mouse.x) {
                    self.bring_to_front(0);
                } else if (204..304).contains(&mouse.x) {
                    self.bring_to_front(1);
                }
            } else {
                // Hit-test windows front-to-back
                let mut hit: Option<usize> = None;
                for &idx in self.z_order.iter().rev() {
                    let w = self.windows[idx];
                    if mouse.x >= w.x
                        && mouse.x < w.x + w.w
                        && mouse.y >= w.y
                        && mouse.y < w.y + w.h
                    {
                        hit = Some(idx);
                        break;
                    }
                }

                if let Some(idx) = hit {
                    self.bring_to_front(idx);
                    let w = self.windows[idx];
                    if mouse.y < w.y + TITLEBAR_HEIGHT {
                        self.dragging_idx = Some(idx);
                        self.drag_offset_x = mouse.x - w.x;
                        self.drag_offset_y = mouse.y - w.y;
                    }
                }
            }
        } else if mouse.left_btn {
            if let Some(idx) = self.dragging_idx {
                let win = &mut self.windows[idx];
                let max_x = (screen_w - 64).max(0);
                let max_win_y = (max_y - TITLEBAR_HEIGHT).max(0);
                win.x = (mouse.x - self.drag_offset_x).clamp(-win.w + 64, max_x);
                win.y = (mouse.y - self.drag_offset_y).clamp(0, max_win_y);
            }
        } else {
            self.dragging_idx = None;
        }

        self.prev_left_btn = mouse.left_btn;
    }

    fn draw_desktop_bg(&self, gfx: &mut Framebuffer, w: i32, h: i32) {
        let desktop_h = h - TASKBAR_HEIGHT;
        gfx.fill_rect(0, 0, w, desktop_h, BG_OBSIDIAN);

        // Subtle obsidian dot grid every 24px
        let mut y = 12;
        while y < desktop_h {
            let mut x = 12;
            while x < w {
                gfx.put_pixel(x, y, BG_DOT_GRID);
                x += 24;
            }
            y += 24;
        }
    }

    fn draw_terminal_contents(&self, gfx: &mut Framebuffer, cx: i32, cy: i32, cw: i32, ch: i32) {
        gfx.fill_rect(cx, cy, cw, ch, 0x05070B);

        let pad_x = cx + 10;
        let pad_y = cy + 8;
        let line_h = 13;

        vga::with_terminal_snapshot(|cells, cur_row, cur_col| {
            let visible_rows = ((ch - 14) / line_h).max(1) as usize;
            let start_row = TERM_ROWS.saturating_sub(visible_rows);

            for (vis_idx, row_idx) in (start_row..TERM_ROWS).enumerate() {
                let py = pad_y + (vis_idx as i32) * line_h;
                let max_cols = ((cw - 20) / 8).min(TERM_COLS as i32).max(1) as usize;

                for col in 0..max_cols {
                    let cell = cells[row_idx][col];
                    let px = pad_x + (col as i32) * 8;
                    if cell.ch != b' ' {
                        gfx.draw_char(px, py, cell.ch, cell.fg.to_rgb(), None);
                    }
                    if row_idx == cur_row && col == cur_col && (idt::ticks() / 30) % 2 == 0 {
                        gfx.fill_rect(px, py + 8, 7, 2, 0x22D3EE);
                    }
                }
            }
        });
    }

    fn draw_window(&mut self, gfx: &mut Framebuffer, win_idx: usize, is_active: bool) {
        let win = self.windows[win_idx];

        // Window body + 1px crisp border
        gfx.fill_rect(win.x, win.y, win.w, win.h, WIN_BODY_BG);
        gfx.draw_rect_outline(
            win.x,
            win.y,
            win.w,
            win.h,
            if is_active { WIN_BORDER_ACTIVE } else { WIN_BORDER },
        );

        // Titlebar
        let tb_bg = if is_active { TITLEBAR_ACTIVE } else { TITLEBAR_BG };
        gfx.fill_rect(win.x + 1, win.y + 1, win.w - 2, TITLEBAR_HEIGHT - 1, tb_bg);
        gfx.fill_rect(win.x + 1, win.y + TITLEBAR_HEIGHT, win.w - 2, 1, WIN_BORDER);

        // Window indicator dot + title
        let dot_color = match win.kind {
            WindowKind::Torus3D => 0x22D3EE,
            WindowKind::Terminal => 0x10B981,
        };
        gfx.fill_rect(win.x + 10, win.y + 10, 6, 6, dot_color);
        gfx.draw_str(
            win.x + 24,
            win.y + 9,
            win.title,
            if is_active { 0xF1F5F9 } else { 0x94A3B8 },
            Some(tb_bg),
        );

        // Client area
        let cx = win.x + 1;
        let cy = win.y + TITLEBAR_HEIGHT + 1;
        let cw = win.w - 2;
        let ch = win.h - TITLEBAR_HEIGHT - 2;

        match win.kind {
            WindowKind::Torus3D => self.torus.render(gfx, cx, cy, cw, ch),
            WindowKind::Terminal => self.draw_terminal_contents(gfx, cx, cy, cw, ch),
        }
    }

    fn draw_taskbar(&self, gfx: &mut Framebuffer, w: i32, h: i32) {
        let ty = h - TASKBAR_HEIGHT;
        gfx.fill_rect(0, ty, w, TASKBAR_HEIGHT, TASKBAR_BG);
        gfx.fill_rect(0, ty, w, 1, WIN_BORDER);

        // Brand pill
        gfx.fill_rect(8, ty + 4, 80, 20, 0x0E7490);
        gfx.draw_str(16, ty + 10, "X-RAY OS", 0xECFEFF, Some(0x0E7490));

        // Window buttons
        let active_idx = self.z_order[1];
        let btn_titles = [(0usize, 96, "Torus3D"), (1usize, 204, "Terminal")];
        for (idx, bx, label) in btn_titles {
            let active = active_idx == idx;
            let bg = if active { 0x1E293B } else { 0x0F172A };
            let border = if active { 0x22D3EE } else { 0x1F2937 };
            gfx.fill_rect(bx, ty + 4, 100, 20, bg);
            gfx.draw_rect_outline(bx, ty + 4, 100, 20, border);
            gfx.draw_str(
                bx + 12,
                ty + 10,
                label,
                if active { 0xE2E8F0 } else { 0x64748B },
                Some(bg),
            );
        }

        // Right side: Live heap usage + uptime
        struct StatusBuf {
            buf: [u8; 64],
            len: usize,
        }
        impl Write for StatusBuf {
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

        let (alloc_cnt, alloc_bytes) = heap::stats();
        let total_secs = idt::uptime_ms() / 1000;
        let hrs = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;

        let mut sb = StatusBuf {
            buf: [0; 64],
            len: 0,
        };
        let _ = write!(
            sb,
            "HEAP: {} ({}K/2048K)  |  {:02}:{:02}:{:02}",
            alloc_cnt,
            alloc_bytes / 1024,
            hrs,
            mins,
            secs
        );
        if let Ok(s) = core::str::from_utf8(&sb.buf[..sb.len]) {
            let text_w = (s.len() as i32) * 8;
            gfx.draw_str(w - text_w - 12, ty + 10, s, 0x94A3B8, Some(TASKBAR_BG));
        }
    }

    /// Draws a crisp 12x18 white arrow cursor with a 1px black outline on top of all windows.
    fn draw_cursor(&self, gfx: &mut Framebuffer, mx: i32, my: i32) {
        // 0 = transparent, 1 = black outline, 2 = white fill
        #[rustfmt::skip]
        const CURSOR: [[u8; 12]; 18] = [
            [1,0,0,0,0,0,0,0,0,0,0,0],
            [1,1,0,0,0,0,0,0,0,0,0,0],
            [1,2,1,0,0,0,0,0,0,0,0,0],
            [1,2,2,1,0,0,0,0,0,0,0,0],
            [1,2,2,2,1,0,0,0,0,0,0,0],
            [1,2,2,2,2,1,0,0,0,0,0,0],
            [1,2,2,2,2,2,1,0,0,0,0,0],
            [1,2,2,2,2,2,2,1,0,0,0,0],
            [1,2,2,2,2,2,2,2,1,0,0,0],
            [1,2,2,2,2,2,2,2,2,1,0,0],
            [1,2,2,2,2,2,2,2,2,2,1,0],
            [1,2,2,2,2,2,2,1,1,1,1,1],
            [1,2,2,2,1,2,2,1,0,0,0,0],
            [1,2,2,1,0,1,2,2,1,0,0,0],
            [1,2,1,0,0,1,2,2,1,0,0,0],
            [1,1,0,0,0,0,1,2,2,1,0,0],
            [1,0,0,0,0,0,1,2,2,1,0,0],
            [0,0,0,0,0,0,0,1,1,0,0,0],
        ];

        for (ry, row) in CURSOR.iter().enumerate() {
            for (rx, &px) in row.iter().enumerate() {
                match px {
                    1 => gfx.put_pixel(mx + rx as i32, my + ry as i32, 0x000000),
                    2 => gfx.put_pixel(mx + rx as i32, my + ry as i32, 0xFFFFFF),
                    _ => {}
                }
            }
        }
    }

    pub fn render_frame(&mut self, gfx: &mut Framebuffer) {
        let w = gfx.width();
        let h = gfx.height();
        let mouse = mouse::state();

        self.handle_mouse(mouse, w, h);
        self.torus.step();

        self.draw_desktop_bg(gfx, w, h);

        let back_idx = self.z_order[0];
        let front_idx = self.z_order[1];
        self.draw_window(gfx, back_idx, false);
        self.draw_window(gfx, front_idx, true);

        self.draw_taskbar(gfx, w, h);
        self.draw_cursor(gfx, mouse.x, mouse.y);

        gfx.present();
    }
}

/// Renders a full-screen deep crimson (`#7F1D1D`) Kernel Panic BSOD on the linear framebuffer.
pub fn render_panic_screen(gfx: &mut Framebuffer, reason: &str, regs: &RegisterSnapshot) {
    let w = gfx.width();
    let h = gfx.height();
    let crimson: u32 = 0x7F1D1D;
    let dark_crimson: u32 = 0x450A0A;
    let white: u32 = 0xFFFFFF;
    let soft_rose: u32 = 0xFECACA;
    let amber: u32 = 0xFCD34D;

    gfx.fill_rect(0, 0, w, h, crimson);
    gfx.draw_rect_outline(24, 24, w - 48, h - 48, soft_rose);

    // Header banner
    gfx.fill_rect(48, 48, w - 96, 36, dark_crimson);
    gfx.draw_rect_outline(48, 48, w - 96, 36, white);
    gfx.draw_str(
        68,
        62,
        "*** KERNEL PANIC - UNRECOVERABLE FAULT ***",
        white,
        Some(dark_crimson),
    );

    gfx.draw_str(56, 112, "FAULT REASON:", amber, Some(crimson));
    gfx.draw_str(172, 112, reason, white, Some(crimson));
    gfx.draw_str(
        56,
        134,
        "TARGET: i686-unknown-none (32-bit Protected Mode, Interrupts Disabled)",
        soft_rose,
        Some(crimson),
    );

    gfx.fill_rect(56, 162, w - 112, 1, soft_rose);
    gfx.draw_str(56, 180, "CPU REGISTER DUMP:", amber, Some(crimson));

    struct LineBuf {
        buf: [u8; 96],
        len: usize,
    }
    impl Write for LineBuf {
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

    let rows: [(&str, u32, &str, u32, &str, u32); 4] = [
        ("EAX", regs.eax, "EBX", regs.ebx, "ECX", regs.ecx),
        ("EDX", regs.edx, "ESI", regs.esi, "EDI", regs.edi),
        ("EBP", regs.ebp, "ESP", regs.esp, "EIP", regs.eip),
        ("EFLAGS", regs.eflags, "CR0", regs.cr0, "CR3", regs.cr3),
    ];

    for (i, (k1, v1, k2, v2, k3, v3)) in rows.iter().enumerate() {
        let mut lb = LineBuf {
            buf: [0; 96],
            len: 0,
        };
        let _ = write!(
            lb,
            "{:<6}= 0x{:08X}    {:<6}= 0x{:08X}    {:<6}= 0x{:08X}",
            k1, v1, k2, v2, k3, v3
        );
        if let Ok(line) = core::str::from_utf8(&lb.buf[..lb.len]) {
            gfx.draw_str(56, 210 + (i as i32) * 24, line, white, Some(crimson));
        }
    }

    gfx.fill_rect(56, 326, w - 112, 1, soft_rose);
    gfx.draw_str(
        56,
        352,
        "CPU HALTED (CLI; HLT). Telemetry event emitted to COM1 Silicon Debugger.",
        soft_rose,
        Some(crimson),
    );
    gfx.draw_str(
        56,
        376,
        "Use 'Reboot OS (1s)' in X-Ray OS Workbench or reset VM to recover.",
        amber,
        Some(crimson),
    );

    gfx.present();
}
