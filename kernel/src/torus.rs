//! Pure-Rust 3D Wireframe Torus Software Rasterizer (16.16 Fixed-Point Integer Math).
//!
//! Zero floating-point (`f32`/`f64`) or SSE instructions. Uses a const 256-entry
//! fixed-point sine/cosine LUT (`-65536..=65536`) and integer Bresenham line drawing.

use core::fmt::Write;

use crate::gfx::Framebuffer;
use crate::idt;

const FP_ONE: i32 = 65536;
const MAJOR_STEPS: usize = 16;
const MINOR_STEPS: usize = 10;
pub const VERTEX_COUNT: usize = MAJOR_STEPS * MINOR_STEPS; // 160
pub const EDGE_COUNT: usize = VERTEX_COUNT * 2; // 320

#[rustfmt::skip]
const SIN_LUT: [i32; 256] = [
    0, 1608, 3216, 4821, 6424, 8022, 9616, 11204,
    12785, 14359, 15924, 17479, 19024, 20557, 22078, 23586,
    25080, 26558, 28020, 29466, 30893, 32303, 33692, 35062,
    36410, 37736, 39040, 40320, 41576, 42806, 44011, 45190,
    46341, 47464, 48559, 49624, 50660, 51665, 52639, 53581,
    54491, 55368, 56212, 57022, 57798, 58538, 59244, 59914,
    60547, 61145, 61705, 62228, 62714, 63162, 63572, 63944,
    64277, 64571, 64827, 65043, 65220, 65358, 65457, 65516,
    65536, 65516, 65457, 65358, 65220, 65043, 64827, 64571,
    64277, 63944, 63572, 63162, 62714, 62228, 61705, 61145,
    60547, 59914, 59244, 58538, 57798, 57022, 56212, 55368,
    54491, 53581, 52639, 51665, 50660, 49624, 48559, 47464,
    46341, 45190, 44011, 42806, 41576, 40320, 39040, 37736,
    36410, 35062, 33692, 32303, 30893, 29466, 28020, 26558,
    25080, 23586, 22078, 20557, 19024, 17479, 15924, 14359,
    12785, 11204, 9616, 8022, 6424, 4821, 3216, 1608,
    0, -1608, -3216, -4821, -6424, -8022, -9616, -11204,
    -12785, -14359, -15924, -17479, -19024, -20557, -22078, -23586,
    -25080, -26558, -28020, -29466, -30893, -32303, -33692, -35062,
    -36410, -37736, -39040, -40320, -41576, -42806, -44011, -45190,
    -46341, -47464, -48559, -49624, -50660, -51665, -52639, -53581,
    -54491, -55368, -56212, -57022, -57798, -58538, -59244, -59914,
    -60547, -61145, -61705, -62228, -62714, -63162, -63572, -63944,
    -64277, -64571, -64827, -65043, -65220, -65358, -65457, -65516,
    -65536, -65516, -65457, -65358, -65220, -65043, -64827, -64571,
    -64277, -63944, -63572, -63162, -62714, -62228, -61705, -61145,
    -60547, -59914, -59244, -58538, -57798, -57022, -56212, -55368,
    -54491, -53581, -52639, -51665, -50660, -49624, -48559, -47464,
    -46341, -45190, -44011, -42806, -41576, -40320, -39040, -37736,
    -36410, -35062, -33692, -32303, -30893, -29466, -28020, -26558,
    -25080, -23586, -22078, -20557, -19024, -17479, -15924, -14359,
    -12785, -11204, -9616, -8022, -6424, -4821, -3216, -1608,
];

#[inline]
fn fp_mul(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) >> 16) as i32
}

/// Interpolated fixed-point sine (`angle_fp`: `0..65535` = `0..2*PI`).
#[inline]
fn sin_fp(angle_fp: u16) -> i32 {
    let idx0 = (angle_fp >> 8) as usize;
    let idx1 = (idx0 + 1) & 0xFF;
    let frac = (angle_fp & 0xFF) as i32;
    let s0 = SIN_LUT[idx0];
    let s1 = SIN_LUT[idx1];
    s0 + (((s1 - s0) * frac) >> 8)
}

#[inline]
fn cos_fp(angle_fp: u16) -> i32 {
    sin_fp(angle_fp.wrapping_add(64 << 8))
}

#[derive(Clone, Copy)]
struct Vec3 {
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Clone, Copy)]
struct ScreenPt {
    x: i32,
    y: i32,
    z: i32,
}

pub struct TorusRenderer {
    vertices: [Vec3; VERTEX_COUNT],
    projected: [ScreenPt; VERTEX_COUNT],
    angle_x: u16,
    angle_y: u16,
    last_render_ticks: u32,
}

impl TorusRenderer {
    pub fn new() -> Self {
        let mut vertices = [Vec3 { x: 0, y: 0, z: 0 }; VERTEX_COUNT];
        let major_r: i32 = (FP_ONE * 135) / 100; // 1.35
        let minor_r: i32 = (FP_ONE * 55) / 100; // 0.55

        for i in 0..MAJOR_STEPS {
            let theta_fp = ((i as u32 * 65536) / MAJOR_STEPS as u32) as u16;
            let cos_t = cos_fp(theta_fp);
            let sin_t = sin_fp(theta_fp);

            for j in 0..MINOR_STEPS {
                let phi_fp = ((j as u32 * 65536) / MINOR_STEPS as u32) as u16;
                let cos_p = cos_fp(phi_fp);
                let sin_p = sin_fp(phi_fp);

                let ring_r = major_r + fp_mul(minor_r, cos_p);
                let idx = i * MINOR_STEPS + j;
                vertices[idx] = Vec3 {
                    x: fp_mul(ring_r, cos_t),
                    y: fp_mul(minor_r, sin_p),
                    z: fp_mul(ring_r, sin_t),
                };
            }
        }

        Self {
            vertices,
            projected: [ScreenPt { x: 0, y: 0, z: 0 }; VERTEX_COUNT],
            angle_x: 24 << 8,
            angle_y: 16 << 8,
            last_render_ticks: 0,
        }
    }

    pub fn step(&mut self) {
        self.angle_x = self.angle_x.wrapping_add(190);
        self.angle_y = self.angle_y.wrapping_add(290);
    }

    #[inline]
    fn rotate_and_project(
        v: Vec3,
        sx: i32,
        cx: i32,
        sy: i32,
        cy: i32,
        center_x: i32,
        center_y: i32,
        proj_scale: i32,
    ) -> ScreenPt {
        // Rotate around X axis
        let y1 = fp_mul(v.y, cx) - fp_mul(v.z, sx);
        let z1 = fp_mul(v.y, sx) + fp_mul(v.z, cx);
        let x1 = v.x;

        // Rotate around Y axis
        let x2 = fp_mul(x1, cy) + fp_mul(z1, sy);
        let z2 = -fp_mul(x1, sy) + fp_mul(z1, cy);
        let y2 = y1;

        // Perspective projection: camera at Z = -4.2
        let camera_dist = (FP_ONE * 42) / 10;
        let denom = (camera_dist + z2).max(FP_ONE / 2);
        let px = center_x + ((x2 as i64 * proj_scale as i64) / denom as i64) as i32;
        let py = center_y - ((y2 as i64 * proj_scale as i64) / denom as i64) as i32;
        ScreenPt { x: px, y: py, z: z2 }
    }

    /// Renders the 3D wireframe torus, XYZ coordinate axes, and overlay HUD inside `(vx, vy, vw, vh)`.
    pub fn render(&mut self, gfx: &mut Framebuffer, vx: i32, vy: i32, vw: i32, vh: i32) {
        let start_tick = idt::ticks();

        // Viewport background & subtle crosshair
        gfx.fill_rect(vx, vy, vw, vh, 0x05070B);
        let center_x = vx + vw / 2;
        let center_y = vy + vh / 2;
        gfx.draw_line_clipped(center_x - 8, center_y, center_x + 8, center_y, 0x162032, vx, vy, vw, vh);
        gfx.draw_line_clipped(center_x, center_y - 8, center_x, center_y + 8, 0x162032, vx, vy, vw, vh);

        let sx = sin_fp(self.angle_x);
        let cx = cos_fp(self.angle_x);
        let sy = sin_fp(self.angle_y);
        let cy = cos_fp(self.angle_y);
        let proj_scale = vw.min(vh) * 95 / 100;

        // Draw RGB XYZ Coordinate Axes (length 1.0 in 16.16 fixed-point)
        let axis_len = FP_ONE;
        let origin = Self::rotate_and_project(
            Vec3 { x: 0, y: 0, z: 0 },
            sx,
            cx,
            sy,
            cy,
            center_x,
            center_y,
            proj_scale,
        );
        let axis_x = Self::rotate_and_project(
            Vec3 { x: axis_len, y: 0, z: 0 },
            sx,
            cx,
            sy,
            cy,
            center_x,
            center_y,
            proj_scale,
        );
        let axis_y = Self::rotate_and_project(
            Vec3 { x: 0, y: axis_len, z: 0 },
            sx,
            cx,
            sy,
            cy,
            center_x,
            center_y,
            proj_scale,
        );
        let axis_z = Self::rotate_and_project(
            Vec3 { x: 0, y: 0, z: axis_len },
            sx,
            cx,
            sy,
            cy,
            center_x,
            center_y,
            proj_scale,
        );

        gfx.draw_line_clipped(origin.x, origin.y, axis_x.x, axis_x.y, 0xF43F5E, vx, vy, vw, vh); // +X Red
        gfx.draw_line_clipped(origin.x, origin.y, axis_y.x, axis_y.y, 0x10B981, vx, vy, vw, vh); // +Y Green
        gfx.draw_line_clipped(origin.x, origin.y, axis_z.x, axis_z.y, 0x3B82F6, vx, vy, vw, vh); // +Z Blue

        // Project all 160 torus vertices
        for idx in 0..VERTEX_COUNT {
            self.projected[idx] = Self::rotate_and_project(
                self.vertices[idx],
                sx,
                cx,
                sy,
                cy,
                center_x,
                center_y,
                proj_scale,
            );
        }

        // Draw 320 wireframe edges with subtle depth-based cyan intensity
        for i in 0..MAJOR_STEPS {
            let next_i = (i + 1) % MAJOR_STEPS;
            for j in 0..MINOR_STEPS {
                let next_j = (j + 1) % MINOR_STEPS;
                let a = self.projected[i * MINOR_STEPS + j];
                let b = self.projected[i * MINOR_STEPS + next_j];
                let c = self.projected[next_i * MINOR_STEPS + j];

                let color_ab = if (a.z + b.z) < 0 { 0x22D3EE } else { 0x0E7490 };
                let color_ac = if (a.z + c.z) < 0 { 0x22D3EE } else { 0x0E7490 };

                gfx.draw_line_clipped(a.x, a.y, b.x, b.y, color_ab, vx, vy, vw, vh);
                gfx.draw_line_clipped(a.x, a.y, c.x, c.y, color_ac, vx, vy, vw, vh);
            }
        }

        let end_tick = idt::ticks();
        self.last_render_ticks = end_tick.wrapping_sub(start_tick);

        // HUD Overlay
        struct HudBuf {
            buf: [u8; 64],
            len: usize,
        }
        impl Write for HudBuf {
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

        let mut hud = HudBuf {
            buf: [0; 64],
            len: 0,
        };
        let _ = write!(
            hud,
            "V: {} | E: {} | {}ms",
            VERTEX_COUNT,
            EDGE_COUNT,
            self.last_render_ticks.saturating_mul(10)
        );
        if let Ok(s) = core::str::from_utf8(&hud.buf[..hud.len]) {
            gfx.draw_str(vx + 10, vy + 10, s, 0x94A3B8, Some(0x05070B));
        }

        gfx.draw_str(vx + 10, vy + vh - 16, "X", 0xF43F5E, Some(0x05070B));
        gfx.draw_str(vx + 22, vy + vh - 16, "Y", 0x10B981, Some(0x05070B));
        gfx.draw_str(vx + 34, vy + vh - 16, "Z", 0x3B82F6, Some(0x05070B));
        gfx.draw_str(vx + vw - 118, vy + vh - 16, "16.16 FIXED-PT", 0x475569, Some(0x05070B));
    }
}
