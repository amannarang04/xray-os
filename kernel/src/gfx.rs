//! Double-buffered 32bpp Linear Framebuffer driver (`0x00800000..0x00C00000` backbuffer).

use crate::font;

pub const BACKBUFFER_START: u32 = 0x0080_0000;
pub const BACKBUFFER_SIZE: u32 = 0x0040_0000; // 4 MiB reserved identity-mapped backbuffer
pub const BACKBUFFER_END: u32 = BACKBUFFER_START + BACKBUFFER_SIZE;

#[derive(Clone, Copy)]
pub struct FramebufferInfo {
    pub addr: u32,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
    pub bpp: u8,
    pub fb_type: u8,
    pub red_pos: u8,
    pub green_pos: u8,
    pub blue_pos: u8,
}

pub struct Framebuffer {
    fb_addr: usize,
    back_addr: usize,
    pitch_pixels: usize,
    width: usize,
    height: usize,
    bpp: u8,
    red_pos: u8,
    green_pos: u8,
    blue_pos: u8,
    native_xrgb: bool,
}

impl Framebuffer {
    pub fn new(info: FramebufferInfo) -> Self {
        let bytes_per_pixel = (info.bpp as usize).max(8) / 8;
        let pitch_pixels = (info.pitch as usize) / bytes_per_pixel.max(1);
        let red_pos = info.red_pos;
        let green_pos = info.green_pos;
        let blue_pos = info.blue_pos;
        let native_xrgb = red_pos == 16 && green_pos == 8 && blue_pos == 0;

        unsafe {
            core::ptr::write_bytes(BACKBUFFER_START as *mut u8, 0, BACKBUFFER_SIZE as usize);
        }

        Self {
            fb_addr: info.addr as usize,
            back_addr: BACKBUFFER_START as usize,
            pitch_pixels,
            width: info.width as usize,
            height: info.height as usize,
            bpp: info.bpp,
            red_pos,
            green_pos,
            blue_pos,
            native_xrgb,
        }
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width as i32
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height as i32
    }

    #[inline]
    fn pack(&self, rgb: u32) -> u32 {
        if self.native_xrgb {
            rgb & 0x00FF_FFFF
        } else {
            let r = (rgb >> 16) & 0xFF;
            let g = (rgb >> 8) & 0xFF;
            let b = rgb & 0xFF;
            (r << self.red_pos) | (g << self.green_pos) | (b << self.blue_pos)
        }
    }

    #[inline]
    pub fn put_pixel(&mut self, x: i32, y: i32, rgb: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let color = self.pack(rgb);
        let idx = (y as usize) * self.pitch_pixels + (x as usize);
        unsafe {
            if self.bpp == 32 {
                *((self.back_addr as *mut u32).add(idx)) = color;
            } else if self.bpp == 24 {
                let p = (self.back_addr as *mut u8).add(idx * 3);
                *p = (color & 0xFF) as u8;
                *p.add(1) = ((color >> 8) & 0xFF) as u8;
                *p.add(2) = ((color >> 16) & 0xFF) as u8;
            }
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        let color = self.pack(rgb);
        if self.bpp == 32 {
            let span = (x1 - x0) as usize;
            let back = self.back_addr as *mut u32;
            for row in y0..y1 {
                let row_ptr = unsafe { back.add((row as usize) * self.pitch_pixels + x0 as usize) };
                let slice = unsafe { core::slice::from_raw_parts_mut(row_ptr, span) };
                slice.fill(color);
            }
        } else {
            for row in y0..y1 {
                for col in x0..x1 {
                    self.put_pixel(col, row, rgb);
                }
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, rgb);
        self.fill_rect(x, y + h - 1, w, 1, rgb);
        self.fill_rect(x, y, 1, h, rgb);
        self.fill_rect(x + w - 1, y, 1, h, rgb);
    }

    /// Integer Bresenham line rasterizer.
    pub fn draw_line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, rgb: u32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            self.put_pixel(x0, y0, rgb);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    /// Integer Bresenham line rasterizer clipped strictly inside `[clip_x..clip_x+clip_w, clip_y..clip_y+clip_h)`.
    pub fn draw_line_clipped(
        &mut self,
        mut x0: i32,
        mut y0: i32,
        x1: i32,
        y1: i32,
        rgb: u32,
        clip_x: i32,
        clip_y: i32,
        clip_w: i32,
        clip_h: i32,
    ) {
        let cx1 = clip_x + clip_w;
        let cy1 = clip_y + clip_h;
        // Quick trivial reject
        if (x0 < clip_x && x1 < clip_x)
            || (x0 >= cx1 && x1 >= cx1)
            || (y0 < clip_y && y1 < clip_y)
            || (y0 >= cy1 && y1 >= cy1)
        {
            return;
        }

        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;

        loop {
            if x0 >= clip_x && x0 < cx1 && y0 >= clip_y && y0 < cy1 {
                self.put_pixel(x0, y0, rgb);
            }
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn draw_char(&mut self, x: i32, y: i32, ch: u8, fg: u32, bg: Option<u32>) {
        let rows = font::glyph(ch);
        for (ry, row_bits) in rows.iter().enumerate() {
            let py = y + ry as i32;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for rx in 0..8 {
                let px = x + rx as i32;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let set = ((row_bits >> (7 - rx)) & 1) != 0;
                if set {
                    self.put_pixel(px, py, fg);
                } else if let Some(bg_col) = bg {
                    self.put_pixel(px, py, bg_col);
                }
            }
        }
    }

    pub fn draw_str(&mut self, x: i32, y: i32, s: &str, fg: u32, bg: Option<u32>) {
        let mut cx = x;
        for b in s.bytes() {
            self.draw_char(cx, y, b, fg, bg);
            cx += 8;
        }
    }

    /// Presents the RAM backbuffer to the hardware linear framebuffer via fast `u32` copy.
    pub fn present(&self) {
        if self.bpp == 32 {
            let total_dwords = self.height * self.pitch_pixels;
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.back_addr as *const u32,
                    self.fb_addr as *mut u32,
                    total_dwords,
                );
            }
        } else {
            let total_bytes = self.height * self.pitch_pixels * ((self.bpp as usize) / 8);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.back_addr as *const u8,
                    self.fb_addr as *mut u8,
                    total_bytes,
                );
            }
        }
    }
}
