//! X-Ray OS Phase 3 Kernel (`i686-unknown-none`, `#![no_std]`).
//!
//! Includes flat 32-bit GDT, remapped 8259 PIC + 100 Hz PIT, 256-entry IDT with
//! graceful exception recovery (`#DE`, `#PF`, `#GP`), PS/2 keyboard IRQ 1 & mouse IRQ 12,
//! Multiboot2 physical frame allocator, 16 MiB identity paging + MMIO framebuffer mapping,
//! 2 MiB heap, double-buffered 1024x768x32 desktop compositor, and pure-Rust 3D Torus.

#![no_std]
#![no_main]
#![feature(alloc_error_handler)]

extern crate alloc;

pub mod font;
pub mod gdt;
pub mod gfx;
pub mod heap;
pub mod idt;
pub mod io;
pub mod memory;
pub mod mouse;
pub mod paging;
pub mod pic;
pub mod ramfs;
pub mod sched;
pub mod serial;
pub mod torus;
pub mod vga;
pub mod wm;

use core::arch::asm;
use core::fmt::Write;
use core::panic::PanicInfo;

use gfx::{Framebuffer, FramebufferInfo};
use idt::RegisterSnapshot;
use io::{cli, cpuid, cpuid_supported, hlt, read_tsc, sti};
use serial::JsonEscaped;
use vga::VgaColor;
use wm::DesktopCompositor;

const MULTIBOOT2_BOOTLOADER_MAGIC: u32 = 0x36D76289;
const CMD_BUF_CAP: usize = 128;

extern "C" {
    static _kernel_start: u8;
    static _kernel_end: u8;
}

#[repr(C)]
struct Mb2Tag {
    tag_type: u32,
    size: u32,
}

#[repr(C)]
struct Mb2MemoryMapTag {
    tag_type: u32,
    size: u32,
    entry_size: u32,
    entry_version: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Mb2MmapEntry {
    base_addr: u64,
    length: u64,
    kind: u32,
    reserved: u32,
}

#[repr(C)]
struct Mb2BasicMemTag {
    tag_type: u32,
    size: u32,
    mem_lower: u32,
    mem_upper: u32,
}

#[repr(C, packed)]
struct Mb2FramebufferTag {
    tag_type: u32,
    size: u32,
    framebuffer_addr: u64,
    framebuffer_pitch: u32,
    framebuffer_width: u32,
    framebuffer_height: u32,
    framebuffer_bpp: u8,
    framebuffer_type: u8,
    reserved: u16,
}

struct CpuSummary {
    vendor: [u8; 12],
    max_leaf: u32,
    stepping: u8,
    model: u8,
    family: u8,
    has_tsc: bool,
    has_apic: bool,
}

struct BootSummary {
    magic: u32,
    mbi_addr: u32,
    multiboot2_valid: bool,
    kernel_start: u32,
    kernel_end: u32,
    mem_lower_kb: u32,
    mem_upper_kb: u32,
    usable_ram_kb: u64,
    mmap_ptr: usize,
    mmap_len: usize,
    mmap_entry_size: usize,
    bootloader: [u8; 48],
    bootloader_len: usize,
    framebuffer: Option<FramebufferInfo>,
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    cli();
    let seq = serial::next_seq();
    let ts_ms = idt::uptime_ms();
    serial::with_serial(|port| {
        let _ = write!(
            port,
            "{{\"type\":\"panic\",\"seq\":{},\"ts\":{},\"msg\":\"",
            seq, ts_ms
        );
        struct Escaped<'a>(&'a mut serial::SerialPort);
        impl<'a> Write for Escaped<'a> {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                write!(self.0, "{}", JsonEscaped(s))
            }
        }
        let mut ew = Escaped(port);
        let _ = write!(ew, "{}", info.message());
        let _ = port.write_str("\"");
        if let Some(loc) = info.location() {
            let _ = write!(
                port,
                ",\"file\":\"{}\",\"line\":{}",
                JsonEscaped(loc.file()),
                loc.line()
            );
        }
        let _ = port.write_str("}\n");
    });

    vga::with_vga(|vga| {
        vga.set_color(VgaColor::White, VgaColor::Red);
        let _ = writeln!(vga, "\n[KERNEL PANIC] {}", info.message());
        if let Some(loc) = info.location() {
            let _ = writeln!(vga, "  at {}:{}", loc.file(), loc.line());
        }
    });

    loop {
        hlt();
    }
}

fn query_cpu() -> CpuSummary {
    if !cpuid_supported() {
        return CpuSummary {
            vendor: *b"Unknownx86  ",
            max_leaf: 0,
            stepping: 0,
            model: 0,
            family: 5,
            has_tsc: false,
            has_apic: false,
        };
    }

    let leaf0 = cpuid(0, 0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
    vendor[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
    vendor[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());

    let (stepping, model, family, has_tsc, has_apic) = if leaf0.eax >= 1 {
        let leaf1 = cpuid(1, 0);
        let step = (leaf1.eax & 0x0F) as u8;
        let base_model = ((leaf1.eax >> 4) & 0x0F) as u8;
        let base_family = ((leaf1.eax >> 8) & 0x0F) as u8;
        let ext_model = ((leaf1.eax >> 16) & 0x0F) as u8;
        let ext_family = ((leaf1.eax >> 20) & 0xFF) as u8;
        let eff_family = if base_family == 0x0F {
            base_family.saturating_add(ext_family)
        } else {
            base_family
        };
        let eff_model = if base_family == 0x06 || base_family == 0x0F {
            (ext_model << 4) | base_model
        } else {
            base_model
        };
        (
            step,
            eff_model,
            eff_family,
            (leaf1.edx & (1 << 4)) != 0,
            (leaf1.edx & (1 << 9)) != 0,
        )
    } else {
        (0, 0, 5, false, false)
    };

    CpuSummary {
        vendor,
        max_leaf: leaf0.eax,
        stepping,
        model,
        family,
        has_tsc,
        has_apic,
    }
}

fn parse_multiboot2(magic: u32, mbi_addr: u32) -> BootSummary {
    let kernel_start = core::ptr::addr_of!(_kernel_start) as u32;
    let kernel_end = core::ptr::addr_of!(_kernel_end) as u32;
    let multiboot2_valid =
        magic == MULTIBOOT2_BOOTLOADER_MAGIC && mbi_addr != 0 && (mbi_addr & 7) == 0;

    let mut summary = BootSummary {
        magic,
        mbi_addr,
        multiboot2_valid,
        kernel_start,
        kernel_end,
        mem_lower_kb: 0,
        mem_upper_kb: 0,
        usable_ram_kb: 0,
        mmap_ptr: 0,
        mmap_len: 0,
        mmap_entry_size: 0,
        bootloader: [0u8; 48],
        bootloader_len: 0,
        framebuffer: None,
    };

    if !multiboot2_valid {
        return summary;
    }

    let base = mbi_addr as usize;
    let total_size = unsafe { core::ptr::read_volatile(base as *const u32) } as usize;
    if total_size < 16 || total_size > 1024 * 1024 {
        summary.multiboot2_valid = false;
        return summary;
    }

    let mut offset = 8usize;
    while offset + 8 <= total_size {
        let tag_ptr = (base + offset) as *const Mb2Tag;
        let tag = unsafe { core::ptr::read_unaligned(tag_ptr) };
        if tag.tag_type == 0 || tag.size < 8 {
            break;
        }

        match tag.tag_type {
            2 => {
                let str_ptr = (base + offset + 8) as *const u8;
                let max_bytes = (tag.size as usize).saturating_sub(8).min(48);
                let mut len = 0usize;
                while len < max_bytes {
                    let b = unsafe { core::ptr::read_volatile(str_ptr.add(len)) };
                    if b == 0 {
                        break;
                    }
                    summary.bootloader[len] = b;
                    len += 1;
                }
                summary.bootloader_len = len;
            }
            4 if tag.size >= 16 => {
                let mem_tag = unsafe {
                    core::ptr::read_unaligned((base + offset) as *const Mb2BasicMemTag)
                };
                summary.mem_lower_kb = mem_tag.mem_lower;
                summary.mem_upper_kb = mem_tag.mem_upper;
            }
            6 if tag.size >= 16 => {
                let mmap_tag = unsafe {
                    core::ptr::read_unaligned((base + offset) as *const Mb2MemoryMapTag)
                };
                if mmap_tag.entry_size >= 20 {
                    let entries_start = base + offset + 16;
                    let entries_bytes = (tag.size as usize).saturating_sub(16);
                    let count = entries_bytes / (mmap_tag.entry_size as usize);
                    summary.mmap_ptr = entries_start;
                    summary.mmap_len = count;
                    summary.mmap_entry_size = mmap_tag.entry_size as usize;

                    let mut usable_bytes: u64 = 0;
                    for i in 0..count {
                        let entry = unsafe {
                            core::ptr::read_unaligned(
                                (entries_start + i * summary.mmap_entry_size) as *const Mb2MmapEntry,
                            )
                        };
                        if entry.kind == 1 {
                            usable_bytes = usable_bytes.saturating_add(entry.length);
                        }
                    }
                    summary.usable_ram_kb = usable_bytes / 1024;
                }
            }
            8 if tag.size >= 32 => {
                let fb_tag = unsafe {
                    core::ptr::read_unaligned((base + offset) as *const Mb2FramebufferTag)
                };
                let (red_pos, green_pos, blue_pos) =
                    if fb_tag.framebuffer_type == 1 && tag.size >= 38 {
                        unsafe {
                            let p = (base + offset + 32) as *const u8;
                            (
                                core::ptr::read_volatile(p),
                                core::ptr::read_volatile(p.add(2)),
                                core::ptr::read_volatile(p.add(4)),
                            )
                        }
                    } else {
                        (16, 8, 0)
                    };

                if fb_tag.framebuffer_type == 1
                    && (fb_tag.framebuffer_addr >> 32) == 0
                    && fb_tag.framebuffer_addr != 0
                    && (fb_tag.framebuffer_bpp == 32 || fb_tag.framebuffer_bpp == 24)
                    && fb_tag.framebuffer_width > 0
                    && fb_tag.framebuffer_height > 0
                {
                    summary.framebuffer = Some(FramebufferInfo {
                        addr: fb_tag.framebuffer_addr as u32,
                        pitch: fb_tag.framebuffer_pitch,
                        width: fb_tag.framebuffer_width,
                        height: fb_tag.framebuffer_height,
                        bpp: fb_tag.framebuffer_bpp,
                        fb_type: fb_tag.framebuffer_type,
                        red_pos,
                        green_pos,
                        blue_pos,
                    });
                }
            }
            _ => {}
        }

        let aligned_size = ((tag.size as usize) + 7) & !7;
        offset = offset.saturating_add(aligned_size);
    }

    summary
}

fn mmap_kind_name(kind: u32) -> &'static str {
    match kind {
        1 => "usable",
        2 => "reserved",
        3 => "acpi_reclaimable",
        4 => "acpi_nvs",
        5 => "bad_ram",
        _ => "unknown",
    }
}

fn emit_boot_event(ts_ms: u32, boot: &BootSummary) {
    let bootloader =
        core::str::from_utf8(&boot.bootloader[..boot.bootloader_len]).unwrap_or("unknown");
    let kernel_bytes = boot.kernel_end.saturating_sub(boot.kernel_start);
    telemetry_frame!(
        ts_ms,
        "boot",
        "\"arch\":\"i686\",\"magic\":\"0x{:08x}\",\"mbi_addr\":\"0x{:08x}\",\"multiboot2_valid\":{},\"bootloader\":\"{}\",\"kernel_start\":\"0x{:08x}\",\"kernel_end\":\"0x{:08x}\",\"kernel_bytes\":{},\"usable_ram_kb\":{}",
        boot.magic,
        boot.mbi_addr,
        boot.multiboot2_valid,
        JsonEscaped(bootloader),
        boot.kernel_start,
        boot.kernel_end,
        kernel_bytes,
        boot.usable_ram_kb
    );
}

fn emit_cpu_event(ts_ms: u32, cpu: &CpuSummary) {
    let vendor = core::str::from_utf8(&cpu.vendor).unwrap_or("Unknown");
    telemetry_frame!(
        ts_ms,
        "cpu_info",
        "\"vendor\":\"{}\",\"max_leaf\":{},\"family\":{},\"model\":{},\"stepping\":{},\"has_tsc\":{},\"has_apic\":{}",
        JsonEscaped(vendor.trim()),
        cpu.max_leaf,
        cpu.family,
        cpu.model,
        cpu.stepping,
        cpu.has_tsc,
        cpu.has_apic
    );
}

fn emit_memmap_event(ts_ms: u32, boot: &BootSummary) {
    let seq = serial::next_seq();
    serial::with_serial(|port| {
        let _ = write!(
            port,
            "{{\"type\":\"mem_map\",\"seq\":{},\"ts\":{},\"mem_lower_kb\":{},\"mem_upper_kb\":{},\"usable_ram_kb\":{},\"entries\":[",
            seq, ts_ms, boot.mem_lower_kb, boot.mem_upper_kb, boot.usable_ram_kb
        );

        let emit_count = boot.mmap_len.min(32);
        for i in 0..emit_count {
            let entry = unsafe {
                core::ptr::read_unaligned(
                    (boot.mmap_ptr + i * boot.mmap_entry_size) as *const Mb2MmapEntry,
                )
            };
            if i > 0 {
                let _ = port.write_str(",");
            }
            let _ = write!(
                port,
                "{{\"base\":\"0x{:08x}{:08x}\",\"len_kb\":{},\"kind\":\"{}\"}}",
                (entry.base_addr >> 32) as u32,
                entry.base_addr as u32,
                entry.length / 1024,
                mmap_kind_name(entry.kind)
            );
        }

        let _ = port.write_str("]}\n");
    });
}

fn emit_reg_snapshot(ts_ms: u32, regs: &RegisterSnapshot) {
    telemetry_frame!(
        ts_ms,
        "reg_snapshot",
        "\"eax\":\"0x{:08x}\",\"ebx\":\"0x{:08x}\",\"ecx\":\"0x{:08x}\",\"edx\":\"0x{:08x}\",\"esi\":\"0x{:08x}\",\"edi\":\"0x{:08x}\",\"ebp\":\"0x{:08x}\",\"esp\":\"0x{:08x}\",\"eip\":\"0x{:08x}\",\"eflags\":\"0x{:08x}\",\"cr0\":\"0x{:08x}\",\"cr3\":\"0x{:08x}\"",
        regs.eax,
        regs.ebx,
        regs.ecx,
        regs.edx,
        regs.esi,
        regs.edi,
        regs.ebp,
        regs.esp,
        regs.eip,
        regs.eflags,
        regs.cr0,
        regs.cr3
    );
}

fn emit_heartbeat(ts_ms: u32, ticks: u32, cpu: &CpuSummary) {
    let tsc = if cpu.has_tsc { read_tsc() } else { 0 };
    telemetry_frame!(
        ts_ms,
        "heartbeat",
        "\"ticks\":{},\"tsc_lo\":{},\"tsc_hi\":{},\"uart_tx_bytes\":{},\"uart_rx_bytes\":{}",
        ticks,
        tsc as u32,
        (tsc >> 32) as u32,
        serial::tx_bytes(),
        serial::rx_bytes()
    );
}

fn emit_sched_sample(ts_ms: u32, sample: &sched::SchedSample) {
    let seq = serial::next_seq();
    serial::with_serial(|port| {
        let _ = write!(
            port,
            "{{\"type\":\"sched_sample\",\"seq\":{},\"ts\":{},\"ticks\":{},\"cs_per_sec\":{},\"active_pid\":{},\"slices\":[",
            seq, ts_ms, sample.ticks, sample.cs_per_sec, sample.active_pid
        );

        for i in 0..sample.count {
            let s = sample.slices[i];
            if i > 0 {
                let _ = port.write_str(",");
            }
            let _ = write!(
                port,
                "{{\"pid\":{},\"name\":\"{}\",\"ticks\":{}}}",
                s.pid,
                JsonEscaped(s.name),
                s.ticks
            );
        }

        let _ = port.write_str("]}\n");
    });
}

extern "C" fn trigger_div0() {
    unsafe {
        asm!(
            "xor edx, edx",
            "mov eax, 1",
            "xor ecx, ecx",
            "idiv ecx",
            out("eax") _,
            out("edx") _,
            out("ecx") _,
            options(nomem, nostack)
        );
    }
}

extern "C" fn trigger_pf() {
    unsafe {
        let _ = core::ptr::read_volatile(0xC0DE_0000 as *const u32);
    }
}

fn parse_u32_auto(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u32>().ok()
    }
}

fn parse_hex_u32(s: &str) -> Option<u32> {
    let trimmed = s
        .trim()
        .strip_prefix("0x")
        .or_else(|| s.trim().strip_prefix("0X"))
        .unwrap_or(s.trim());
    u32::from_str_radix(trimmed, 16).ok()
}

fn execute_command(
    raw_cmd: &str,
    ts_ms: u32,
    ticks: u32,
    boot: &BootSummary,
    cpu: &CpuSummary,
    gfx_fb: Option<&mut Framebuffer>,
) {
    let cmd = raw_cmd.trim();
    if cmd.is_empty() {
        return;
    }

    if cmd == "ping" {
        telemetry_frame!(ts_ms, "pong", "\"uptime_ms\":{},\"ticks\":{}", ts_ms, ticks);
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightGreen, VgaColor::Black);
            let _ = writeln!(vga, "[CMD] ping -> pong (uptime={}ms)", ts_ms);
        });
    } else if cmd == "help" {
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"help\",\"ok\":true,\"msg\":\"Commands: help, sysinfo, resume, panic, ls, cat <file>, touch <file>, write <file> <text>, rm <file>, ps, spawn hog, kill <pid>, alloc <kb>, free <id|last>, regs, fault <div0|pf>, poke <addr> <byte>, clear\""
        );
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(
                vga,
                "FS:     ls, cat <file>, touch <file>, write <file> <text>, rm <file>"
            );
            let _ = writeln!(
                vga,
                "Kernel: sysinfo, resume, panic, ps, spawn hog, kill <pid>, regs"
            );
            let _ = writeln!(
                vga,
                "Debug:  alloc <kb>, free <id|last>, fault <div0|pf>, poke, clear"
            );
        });
    } else if cmd == "ls" {
        let entries = ramfs::list();
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "SIZE (B)   NAME");
            vga.set_color(VgaColor::LightGray, VgaColor::Black);
            for (name, size) in entries.iter() {
                let _ = writeln!(vga, "{:<10} {}", size, name);
            }
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"ls\",\"ok\":true,\"msg\":\"Listed {} files in RAMFS\"",
            entries.len()
        );
    } else if let Some(arg) = cmd.strip_prefix("cat ") {
        let filename = arg.trim();
        match ramfs::read(filename) {
            Some(bytes) => {
                let text = core::str::from_utf8(&bytes).unwrap_or("<binary>");
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::White, VgaColor::Black);
                    let _ = writeln!(vga, "--- {} ({} B) ---", filename, bytes.len());
                    vga.set_color(VgaColor::LightGray, VgaColor::Black);
                    let _ = writeln!(vga, "{}", text);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"cat\",\"ok\":true,\"msg\":\"Read {} ({} bytes)\"",
                    JsonEscaped(filename),
                    bytes.len()
                );
            }
            None => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightRed, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] cat: '{}': No such file", filename);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"cat\",\"ok\":false,\"msg\":\"File not found: {}\"",
                    JsonEscaped(filename)
                );
            }
        }
    } else if let Some(arg) = cmd.strip_prefix("touch ") {
        let filename = arg.trim();
        match ramfs::touch(filename) {
            Ok((size, created)) => {
                telemetry_frame!(
                    ts_ms,
                    "fs_event",
                    "\"op\":\"touch\",\"file\":\"{}\",\"size\":{}",
                    JsonEscaped(filename),
                    size
                );
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"touch\",\"ok\":true,\"msg\":\"{} '{}' ({} bytes)\"",
                    if created { "Created" } else { "Touched" },
                    JsonEscaped(filename),
                    size
                );
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightGreen, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] touch {} ({} B)", filename, size);
                });
            }
            Err(err) => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightRed, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] touch error: {}", err);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"touch\",\"ok\":false,\"msg\":\"{}\"",
                    JsonEscaped(err)
                );
            }
        }
    } else if let Some(arg) = cmd.strip_prefix("write ") {
        let trimmed = arg.trim_start();
        let mut split_idx = trimmed.len();
        for (idx, b) in trimmed.bytes().enumerate() {
            if b == b' ' || b == b'\t' {
                split_idx = idx;
                break;
            }
        }
        let filename = &trimmed[..split_idx];
        let content = if split_idx < trimmed.len() {
            trimmed[split_idx + 1..].trim_start_matches([' ', '\t'])
        } else {
            ""
        };

        match ramfs::write(filename, content.as_bytes()) {
            Ok(size) => {
                telemetry_frame!(
                    ts_ms,
                    "fs_event",
                    "\"op\":\"write\",\"file\":\"{}\",\"size\":{}",
                    JsonEscaped(filename),
                    size
                );
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"write\",\"ok\":true,\"msg\":\"Wrote {} bytes to '{}'\"",
                    size,
                    JsonEscaped(filename)
                );
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightGreen, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] write {} ({} B)", filename, size);
                });
            }
            Err(err) => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightRed, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] write error: {}", err);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"write\",\"ok\":false,\"msg\":\"{}\"",
                    JsonEscaped(err)
                );
            }
        }
    } else if let Some(arg) = cmd.strip_prefix("rm ") {
        let filename = arg.trim();
        match ramfs::remove(filename) {
            Ok(prev_size) => {
                telemetry_frame!(
                    ts_ms,
                    "fs_event",
                    "\"op\":\"rm\",\"file\":\"{}\",\"size\":{}",
                    JsonEscaped(filename),
                    prev_size
                );
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"rm\",\"ok\":true,\"msg\":\"Removed '{}' ({} bytes freed)\"",
                    JsonEscaped(filename),
                    prev_size
                );
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::Brown, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] rm {} ({} B)", filename, prev_size);
                });
            }
            Err(err) => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightRed, VgaColor::Black);
                    let _ = writeln!(vga, "[RAMFS] rm error: {}", err);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"rm\",\"ok\":false,\"msg\":\"{}\"",
                    JsonEscaped(err)
                );
            }
        }
    } else if cmd == "sysinfo" {
        let vendor = core::str::from_utf8(&cpu.vendor).unwrap_or("Unknown").trim();
        let cr3 = io::read_cr3();
        let (_alloc_cnt, alloc_bytes) = heap::stats();
        let task_cnt = sched::active_task_count();
        let total_secs = ts_ms / 1000;
        let hrs = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;

        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "+----------------------------------------------------+");
            let _ = writeln!(vga, "|  X-RAY OS v1.0 // i686 Bare-Metal Rust Kernel      |");
            let _ = writeln!(vga, "+----------------------------------------------------+");
            vga.set_color(VgaColor::LightGray, VgaColor::Black);
            let _ = writeln!(
                vga,
                "  CPU:    {} (Fam {} Mod {} Step {})",
                vendor, cpu.family, cpu.model, cpu.stepping
            );
            let _ = writeln!(vga, "  Paging: CR3=0x{:08X} (16 MiB + LFB Mapped)", cr3);
            if let Some(fb_info) = boot.framebuffer {
                let _ = writeln!(
                    vga,
                    "  Video:  {}x{}x{} @ 0x{:08X}",
                    fb_info.width, fb_info.height, fb_info.bpp, fb_info.addr
                );
            } else {
                let _ = writeln!(vga, "  Video:  VGA Text 80x25 @ 0x000B8000");
            }
            let _ = writeln!(
                vga,
                "  Heap:   {} KiB / 2048 KiB  |  Tasks: {} active",
                alloc_bytes / 1024,
                task_cnt
            );
            let _ = writeln!(vga, "  Uptime: {:02}:{:02}:{:02} ({} ms)", hrs, mins, secs, ts_ms);
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"sysinfo\",\"ok\":true,\"msg\":\"X-RAY OS v1.0 // i686 CR3=0x{:08x} tasks={} heap={}KiB/2048KiB\"",
            cr3,
            task_cnt,
            alloc_bytes / 1024
        );
    } else if cmd == "resume" {
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightGreen, VgaColor::Black);
            let _ = writeln!(vga, "=== X-RAY OS // SYSTEMS ENGINEERING PORTFOLIO ===");
            vga.set_color(VgaColor::White, VgaColor::Black);
            let _ = writeln!(vga, "  Author:    Aman  |  GitHub: github.com/aman/xray-os");
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "  Subsystems Built from Scratch in #![no_std] Rust:");
            vga.set_color(VgaColor::LightGray, VgaColor::Black);
            let _ = writeln!(vga, "   * Multiboot2 Bootloader + Flat GDT/IDT/8259 PIC");
            let _ = writeln!(vga, "   * 32-bit Paging (CR3) + Bitmap & Heap Allocators");
            let _ = writeln!(vga, "   * Preemptive Round-Robin Scheduler (100 Hz PIT)");
            let _ = writeln!(vga, "   * Pure-Rust 3D Fixed-Point Torus + Window Manager");
            let _ = writeln!(vga, "   * COM1 NDJSON + v86 Hardware Time-Travel Debugger");
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"resume\",\"ok\":true,\"msg\":\"Rendered portfolio card to terminal\""
        );
    } else if cmd == "panic" {
        cli();
        let regs = RegisterSnapshot::capture_live();
        if let Some(fb) = gfx_fb {
            wm::render_panic_screen(fb, "Manual Kernel Panic", &regs);
        } else {
            vga::with_vga(|vga| {
                vga.set_color(VgaColor::White, VgaColor::Red);
                let _ = writeln!(vga, "\n*** KERNEL PANIC - UNRECOVERABLE FAULT ***");
                let _ = writeln!(
                    vga,
                    "EIP=0x{:08X} ESP=0x{:08X} CR0=0x{:08X} CR3=0x{:08X}",
                    regs.eip, regs.esp, regs.cr0, regs.cr3
                );
            });
        }
        let seq = serial::next_seq();
        serial::with_serial(|port| {
            let _ = write!(
                port,
                "{{\"type\":\"panic\",\"seq\":{},\"ts\":{},\"message\":\"Manual Kernel Panic\",\"msg\":\"Manual Kernel Panic\",\"eip\":\"0x{:08x}\",\"cr3\":\"0x{:08x}\"}}\n",
                seq, ts_ms, regs.eip, regs.cr3
            );
        });
        loop {
            hlt();
        }
    } else if cmd == "ps" {
        let mut rows = [sched::TaskSnapshotRow {
            pid: 0,
            name: "",
            state: sched::TaskState::Unused,
            total_ticks: 0,
        }; sched::MAX_TASKS];
        let count = sched::list_tasks(&mut rows);

        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "PID  NAME           STATE     TICKS");
            vga.set_color(VgaColor::LightGray, VgaColor::Black);
            for row in rows.iter().take(count) {
                let _ = writeln!(
                    vga,
                    "{:<4} {:<14} {:<9} {}",
                    row.pid,
                    row.name,
                    row.state.as_str(),
                    row.total_ticks
                );
            }
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"ps\",\"ok\":true,\"msg\":\"Listed {} active tasks to terminal\"",
            count
        );
    } else if cmd == "spawn hog" {
        match sched::spawn_cpu_hog() {
            Ok(pid) => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::Yellow, VgaColor::Black);
                    let _ = writeln!(vga, "[SCHED] Spawned cpu_hog worker (PID {})", pid);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"spawn hog\",\"ok\":true,\"msg\":\"Spawned cpu_hog task with PID {}\"",
                    pid
                );
            }
            Err(err) => {
                vga::with_vga(|vga| {
                    vga.set_color(VgaColor::LightRed, VgaColor::Black);
                    let _ = writeln!(vga, "[SCHED] spawn hog failed: {}", err);
                });
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"spawn hog\",\"ok\":false,\"msg\":\"{}\"",
                    JsonEscaped(err)
                );
            }
        }
    } else if let Some(arg) = cmd.strip_prefix("kill ") {
        let target_pid = if arg.trim().eq_ignore_ascii_case("hog")
            || arg.trim().eq_ignore_ascii_case("last")
        {
            sched::last_hog_pid()
        } else {
            parse_u32_auto(arg)
        };
        match target_pid {
            Some(pid) => match sched::kill_task(pid) {
                Ok(name) => {
                    vga::with_vga(|vga| {
                        vga.set_color(VgaColor::Brown, VgaColor::Black);
                        let _ = writeln!(vga, "[SCHED] Terminated task PID {} ({})", pid, name);
                    });
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"kill\",\"ok\":true,\"msg\":\"Killed PID {} ({})\"",
                        pid,
                        JsonEscaped(name)
                    );
                }
                Err(err) => {
                    vga::with_vga(|vga| {
                        vga.set_color(VgaColor::LightRed, VgaColor::Black);
                        let _ = writeln!(vga, "[SCHED] kill {} failed: {}", pid, err);
                    });
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"kill\",\"ok\":false,\"msg\":\"{}\"",
                        JsonEscaped(err)
                    );
                }
            },
            None => {
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"kill\",\"ok\":false,\"msg\":\"No matching task PID found\""
                );
            }
        }
    } else if cmd == "status" || cmd == "info" {
        let (free_frames, total_frames) = memory::stats();
        let (alloc_cnt, alloc_bytes) = heap::stats();
        emit_cpu_event(ts_ms, cpu);
        emit_reg_snapshot(ts_ms, &RegisterSnapshot::capture_live());
        emit_heartbeat(ts_ms, ticks, cpu);
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"{}\",\"ok\":true,\"msg\":\"ram={}KiB free_frames={}/{} heap={}({}B) uptime={}ms\"",
            JsonEscaped(cmd),
            boot.usable_ram_kb,
            free_frames,
            total_frames,
            alloc_cnt,
            alloc_bytes,
            ts_ms
        );
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(
                vga,
                "[STATUS] frames={}/{} heap={} allocs ({} B) uptime={}ms",
                free_frames, total_frames, alloc_cnt, alloc_bytes, ts_ms
            );
        });
    } else if cmd == "memmap" {
        emit_memmap_event(ts_ms, boot);
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"memmap\",\"ok\":true,\"msg\":\"Emitted {} memory map entries\"",
            boot.mmap_len
        );
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "[MEMMAP] Emitted {} regions to COM1", boot.mmap_len);
        });
    } else if cmd == "regs" {
        let regs = RegisterSnapshot::capture_live();
        emit_reg_snapshot(ts_ms, &regs);
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"regs\",\"ok\":true,\"msg\":\"Emitted live register snapshot (EIP=0x{:08x}, CR3=0x{:08x})\"",
            regs.eip,
            regs.cr3
        );
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(
                vga,
                "[REGS] EIP=0x{:08X} ESP=0x{:08X} CR0=0x{:08X} CR3=0x{:08X}",
                regs.eip, regs.esp, regs.cr0, regs.cr3
            );
        });
    } else if let Some(arg) = cmd.strip_prefix("alloc ") {
        match parse_u32_auto(arg) {
            Some(kb) => match heap::alloc_tracked(kb as usize) {
                Ok((id, addr, size)) => {
                    telemetry_frame!(
                        ts_ms,
                        "heap_alloc",
                        "\"id\":{},\"addr\":\"0x{:08x}\",\"size\":{}",
                        id,
                        addr,
                        size
                    );
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"alloc\",\"ok\":true,\"msg\":\"Allocated #{} ({} bytes) at 0x{:08x}\"",
                        id,
                        size,
                        addr
                    );
                    vga::with_vga(|vga| {
                        vga.set_color(VgaColor::LightGreen, VgaColor::Black);
                        let _ = writeln!(vga, "[HEAP] alloc #{} -> 0x{:08X} ({} B)", id, addr, size);
                    });
                }
                Err(err) => {
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"alloc\",\"ok\":false,\"msg\":\"{}\"",
                        JsonEscaped(err)
                    );
                }
            },
            None => {
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"alloc\",\"ok\":false,\"msg\":\"Usage: alloc <kb>\""
                );
            }
        }
    } else if let Some(arg) = cmd.strip_prefix("free ") {
        let target_id = if arg.trim().eq_ignore_ascii_case("last") {
            heap::last_active_id()
        } else {
            parse_u32_auto(arg)
        };
        match target_id {
            Some(id) => match heap::free_tracked(id) {
                Ok((fid, addr, size)) => {
                    telemetry_frame!(
                        ts_ms,
                        "heap_free",
                        "\"id\":{},\"addr\":\"0x{:08x}\",\"size\":{}",
                        fid,
                        addr,
                        size
                    );
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"free\",\"ok\":true,\"msg\":\"Freed #{} ({} bytes) at 0x{:08x}\"",
                        fid,
                        size,
                        addr
                    );
                    vga::with_vga(|vga| {
                        vga.set_color(VgaColor::Brown, VgaColor::Black);
                        let _ = writeln!(vga, "[HEAP] free #{} -> 0x{:08X} ({} B zeroed)", fid, addr, size);
                    });
                }
                Err(err) => {
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"free\",\"ok\":false,\"msg\":\"{}\"",
                        JsonEscaped(err)
                    );
                }
            },
            None => {
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"free\",\"ok\":false,\"msg\":\"No active allocation found to free\""
                );
            }
        }
    } else if cmd == "fault div0" {
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::Yellow, VgaColor::Black);
            let _ = writeln!(vga, "[TEST] Triggering #DE Divide-by-Zero...");
        });
        let caught = idt::run_with_fault_guard(trigger_div0);
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"fault div0\",\"ok\":true,\"msg\":\"Recovered cleanly from exception vector {}\"",
            caught.unwrap_or(0)
        );
    } else if cmd == "fault pf" {
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::Yellow, VgaColor::Black);
            let _ = writeln!(vga, "[TEST] Reading unmapped 0xC0DE0000 to trigger #PF...");
        });
        let caught = idt::run_with_fault_guard(trigger_pf);
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"fault pf\",\"ok\":true,\"msg\":\"Recovered cleanly from #PF vector {}\"",
            caught.unwrap_or(14)
        );
    } else if let Some(rest) = cmd.strip_prefix("poke ") {
        let mut parts = rest.split_whitespace();
        let addr_opt = parts.next().and_then(parse_hex_u32);
        let byte_opt = parts
            .next()
            .and_then(parse_hex_u32)
            .filter(|&v| v <= 0xFF)
            .map(|v| v as u8);
        match (addr_opt, byte_opt) {
            (Some(addr), Some(val)) => {
                let in_heap = (addr as usize) >= heap::HEAP_START && (addr as usize) < heap::HEAP_END;
                let in_vga = (0x000B_8000..0x000B_8FA0).contains(&addr);
                if in_heap || in_vga {
                    unsafe {
                        core::ptr::write_volatile(addr as *mut u8, val);
                    }
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"poke\",\"ok\":true,\"msg\":\"Wrote 0x{:02x} to 0x{:08x}\"",
                        val,
                        addr
                    );
                    vga::with_vga(|vga| {
                        vga.set_color(VgaColor::LightGreen, VgaColor::Black);
                        let _ = writeln!(vga, "[POKE] 0x{:08X} <- 0x{:02X}", addr, val);
                    });
                } else {
                    telemetry_frame!(
                        ts_ms,
                        "cmd_reply",
                        "\"cmd\":\"poke\",\"ok\":false,\"msg\":\"Address 0x{:08x} outside safe heap (0x400000..0x600000) or VGA\"",
                        addr
                    );
                }
            }
            _ => {
                telemetry_frame!(
                    ts_ms,
                    "cmd_reply",
                    "\"cmd\":\"poke\",\"ok\":false,\"msg\":\"Usage: poke <hex_addr> <hex_byte>\""
                );
            }
        }
    } else if cmd == "clear" {
        vga::init();
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightCyan, VgaColor::Black);
            let _ = writeln!(vga, "[CMD] Terminal cleared at {}ms", ts_ms);
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"clear\",\"ok\":true,\"msg\":\"Terminal buffer cleared\""
        );
    } else if let Some(rest) = cmd.strip_prefix("vga ") {
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::Yellow, VgaColor::Black);
            let _ = writeln!(vga, "[HOST] {}", rest);
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"vga\",\"ok\":true,\"msg\":\"Printed to terminal: {}\"",
            JsonEscaped(rest)
        );
    } else {
        vga::with_vga(|vga| {
            vga.set_color(VgaColor::LightRed, VgaColor::Black);
            let _ = writeln!(vga, "Unknown command: '{}'. Type 'help'", cmd);
        });
        telemetry_frame!(
            ts_ms,
            "cmd_reply",
            "\"cmd\":\"{}\",\"ok\":false,\"msg\":\"Unknown command. Type 'help' for commands\"",
            JsonEscaped(cmd)
        );
    }
}

/// Kernel main entry point called from `boot/boot.asm`.
#[no_mangle]
pub extern "C" fn kmain(magic: u32, mbi_addr: u32) -> ! {
    serial::init();
    vga::init();
    gdt::init();

    let boot = parse_multiboot2(magic, mbi_addr);
    let cpu = query_cpu();

    // Initialize physical frame allocator (reserving kernel, MBI, 2 MiB heap, and 4 MiB backbuffer)
    memory::init(
        boot.mbi_addr,
        boot.kernel_end,
        boot.mmap_ptr,
        boot.mmap_len,
        boot.mmap_entry_size,
        heap::HEAP_START as u32,
        heap::HEAP_END as u32,
        gfx::BACKBUFFER_START,
        gfx::BACKBUFFER_END,
    );
    let cr3 = paging::init();
    heap::init();
    ramfs::init();

    // Map high MMIO Linear Framebuffer BEFORE touching any pixels or enabling GUI
    let mut gfx_fb: Option<Framebuffer> = None;
    let mut compositor: Option<DesktopCompositor> = None;

    if let Some(fb_info) = boot.framebuffer {
        let fb_size = fb_info.pitch.saturating_mul(fb_info.height);
        paging::map_mmio_range(fb_info.addr, fb_size);
        vga::enable_framebuffer_mode();
        mouse::init(fb_info.width as i32, fb_info.height as i32);
        gfx_fb = Some(Framebuffer::new(fb_info));
        compositor = Some(DesktopCompositor::new());
    }

    // Remap 8259 PIC, start 100 Hz PIT timer, load 256-entry IDT, init scheduler, and enable IRQs
    pic::init();
    pic::init_pit(100);
    idt::init();
    sched::init();
    sti();

    let (free_frames, total_frames) = memory::stats();

    vga::with_vga(|vga| {
        vga.set_color(VgaColor::LightGreen, VgaColor::Black);
        let _ = writeln!(vga, "[OK] GDT (0x08/0x10) | COM1 115200 8N1 | IDT + 8259 PIC (100Hz)");
        let _ = writeln!(
            vga,
            "[OK] Paging ON: CR3=0x{:08X} (16 MiB RAM + FB mapped)",
            cr3
        );
        let _ = writeln!(
            vga,
            "[OK] Heap: 0x{:08X}..0x{:08X} | Frames: {}/{} free",
            heap::HEAP_START,
            heap::HEAP_END,
            free_frames,
            total_frames
        );
        if let Some(fb_info) = boot.framebuffer {
            let _ = writeln!(
                vga,
                "[OK] Framebuffer: {}x{}x{} @ 0x{:08X} (pitch={})",
                fb_info.width, fb_info.height, fb_info.bpp, fb_info.addr, fb_info.pitch
            );
        }
        vga.set_color(VgaColor::LightCyan, VgaColor::Black);
        let vendor = core::str::from_utf8(&cpu.vendor).unwrap_or("Unknown");
        let _ = writeln!(
            vga,
            "[CPU] {} F{}:M{}:S{} | Multiboot2={} | RAM={} MiB",
            vendor.trim(),
            cpu.family,
            cpu.model,
            cpu.stepping,
            boot.multiboot2_valid,
            boot.usable_ram_kb / 1024
        );
        vga.set_color(VgaColor::LightGray, VgaColor::Black);
        let _ = writeln!(
            vga,
            "Type 'help' on PS/2 keyboard or COM1 Silicon Debugger..."
        );
        let _ = writeln!(
            vga,
            "------------------------------------------------------------------------"
        );
    });

    // Emit initial Phase 3 NDJSON telemetry stream
    emit_boot_event(0, &boot);
    emit_cpu_event(0, &cpu);
    emit_memmap_event(0, &boot);
    telemetry_frame!(
        0,
        "paging_ready",
        "\"cr3\":\"0x{:08x}\",\"mapped_mb\":{}",
        cr3,
        paging::IDENTITY_MAP_MB
    );
    if let Some(fb_info) = boot.framebuffer {
        telemetry_frame!(
            0,
            "fb_ready",
            "\"addr\":\"0x{:08x}\",\"width\":{},\"height\":{},\"bpp\":{},\"pitch\":{}",
            fb_info.addr,
            fb_info.width,
            fb_info.height,
            fb_info.bpp,
            fb_info.pitch
        );
    }
    emit_reg_snapshot(0, &RegisterSnapshot::capture_live());
    telemetry_log!(
        0,
        "info",
        "kernel",
        "Phase 4 boot complete (Preemptive Round-Robin Scheduler + Framebuffer Desktop + Paging)"
    );

    let mut serial_buf = [0u8; CMD_BUF_CAP];
    let mut serial_len = 0usize;

    let mut kbd_buf = [0u8; CMD_BUF_CAP];
    let mut kbd_len = 0usize;

    let mut last_render_tick: u32 = 0;

    // Render initial desktop frame immediately before entering idle loop
    if let (Some(fb), Some(wm)) = (gfx_fb.as_mut(), compositor.as_mut()) {
        wm.render_frame(fb);
    }

    loop {
        // 1. Drain COM1 UART RX commands
        while let Some(byte) = serial::try_read_byte() {
            let ts_ms = idt::uptime_ms();
            let ticks = idt::ticks();
            match byte {
                b'\r' | b'\n' => {
                    if serial_len > 0 {
                        if let Ok(cmd_str) = core::str::from_utf8(&serial_buf[..serial_len]) {
                            execute_command(cmd_str, ts_ms, ticks, &boot, &cpu, gfx_fb.as_mut());
                        }
                        serial_len = 0;
                    }
                }
                0x08 | 0x7F => {
                    if serial_len > 0 {
                        serial_len -= 1;
                    }
                }
                b if (0x20..=0x7E).contains(&b) => {
                    if serial_len < CMD_BUF_CAP {
                        serial_buf[serial_len] = b;
                        serial_len += 1;
                    }
                }
                _ => {}
            }
        }

        // 2. Drain PS/2 Keyboard IRQ 1 ring buffer
        while let Some(key_evt) = idt::pop_key_event() {
            let ts_ms = idt::uptime_ms();
            let ticks = idt::ticks();
            let ch = key_evt.ch;

            let key_label: [u8; 1] = [ch];
            let key_str = match ch {
                b'\n' => "Enter",
                0x08 => "Backspace",
                b'\t' => "Tab",
                27 => "Esc",
                b' ' => "Space",
                b if (0x21..=0x7E).contains(&b) => core::str::from_utf8(&key_label).unwrap_or("?"),
                _ => "Key",
            };

            telemetry_frame!(
                ts_ms,
                "irq",
                "\"irq\":1,\"scancode\":{},\"key\":\"{}\"",
                key_evt.scancode,
                JsonEscaped(key_str)
            );

            match ch {
                b'\n' => {
                    vga::with_vga(|vga| {
                        vga.write_byte(b'\n');
                    });
                    if kbd_len > 0 {
                        if let Ok(cmd_str) = core::str::from_utf8(&kbd_buf[..kbd_len]) {
                            execute_command(cmd_str, ts_ms, ticks, &boot, &cpu, gfx_fb.as_mut());
                        }
                        kbd_len = 0;
                    }
                }
                0x08 => {
                    if kbd_len > 0 {
                        kbd_len -= 1;
                        vga::with_vga(|vga| {
                            vga.write_byte(0x08);
                        });
                    }
                }
                b if (0x20..=0x7E).contains(&b) => {
                    if kbd_len < CMD_BUF_CAP {
                        kbd_buf[kbd_len] = b;
                        kbd_len += 1;
                        vga::with_vga(|vga| {
                            vga.set_color(VgaColor::White, VgaColor::Black);
                            vga.write_byte(b);
                        });
                    }
                }
                _ => {}
            }
        }

        // 3. Emit 250ms scheduler profiling sample & 1-second register snapshot + heartbeat
        if let Some(sample) = sched::take_sched_sample() {
            let ts_ms = idt::uptime_ms();
            emit_sched_sample(ts_ms, &sample);
        }

        if let Some(regs) = idt::take_timer_snapshot() {
            let ts_ms = idt::uptime_ms();
            let ticks = idt::ticks();
            emit_reg_snapshot(ts_ms, &regs);
            emit_heartbeat(ts_ms, ticks, &cpu);
        }

        // 4. Render desktop & 3D Torus frame (~33 FPS: every 3 PIT ticks = 30ms)
        let now_ticks = idt::ticks();
        if now_ticks.wrapping_sub(last_render_tick) >= 3 {
            last_render_tick = now_ticks;
            if let (Some(fb), Some(wm)) = (gfx_fb.as_mut(), compositor.as_mut()) {
                wm.render_frame(fb);
            }
        }

        // Sleep CPU until next PIT tick (10ms), keyboard IRQ, or PS/2 mouse IRQ
        hlt();
    }
}
