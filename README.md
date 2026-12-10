# X-Ray OS Workbench

A bare-metal 32-bit x86 operating system kernel (`#![no_std]` Rust + NASM) that boots live inside Chrome via `v86` WebAssembly and pairs with a real-time **Silicon & Kernel Debugger UI** featuring a 2-level Page-Table Walker, Live Hex Memory Diff, CPU Scheduler Flamegraph, and Hardware Time-Travel Scrubber.

---

## Architecture

```text
+------------------------------------------------------------------------------+
|  Bare-Metal 32-bit x86 Kernel (i686-unknown-none, #![no_std], Multiboot2)    |
|  * Flat GDT (0x08/0x10) + 256-entry IDT + 8259 PIC (100 Hz PIT / PS/2)       |
|  * 2-Level Paging (CR3: 16 MiB RAM + High-MMIO Linear Framebuffer)           |
|  * Preemptive Round-Robin Scheduler (wm_desktop, bg_telemetry, idle, hogs)   |
|  * 1024x768x32 Double-Buffered Compositor + 16.16 Fixed-Point 3D Torus       |
+---------------------+-----------------------------------+--------------------+
                      | COM1 UART (0x3F8)                 | Direct Guest RAM
                      | Lightweight NDJSON Control Stream | & Device State
                      v                                   v
+------------------------------------------------------------------------------+
|  v86 WebAssembly x86 PC Emulator (libv86.js + v86.wasm + SeaBIOS + VGABIOS)  |
|  * serial0-output-byte listener      * emulator.read_memory(physAddr, len)   |
|  * serial0_send(cmd)                 * emulator.save_state() / restore_state |
+---------------------+-----------------------------------+--------------------+
                      |                                   |
                      v                                   v
+------------------------------------------------------------------------------+
|  React + TypeScript + Zustand Silicon Workbench (web/)                       |
|  * Left 60%:  1024x768 Linear Framebuffer Viewport + Reboot / Auto-Demo      |
|  * Right 40%: Registers & Fault Banner | CPU Flamegraph | Page-Table Walker  |
|               Live 256B Hex Memory Diff | COM1 NDJSON Stream Inspector       |
|  * Bottom:    10-Snapshot Hardware Time-Travel Scrubber w/ Fault Markers     |
+------------------------------------------------------------------------------+
```

---

## Key Features

- **Multiboot2 & 32-bit Paging (`CR3`):** Parses GRUB2 Multiboot2 memory maps and framebuffer tags (Type 8), builds a 4 KiB frame bitmap allocator, identity-maps `0..16 MiB` (kernel, 2 MiB coalescing heap, 4 MiB backbuffer), and dynamically maps high-MMIO linear framebuffers (`0xFD000000` / `0xE0000000`).
- **Preemptive Round-Robin Multitasking:** Context-switches via `IRQ 0` (`100 Hz` PIT) across `wm_desktop`, `idle`, `bg_telemetry`, and dynamically spawned `cpu_hog` prime-checking workers with `without_interrupts` lock protection and 250 ms `sched_sample` telemetry.
- **1024×768 Desktop & Pure-Rust 3D Wireframe Torus:** Double-buffered window manager with PS/2 mouse (`IRQ 12`), draggable windows, embedded 8×8 ASCII terminal, and a 160-vertex / 320-edge 3D torus rasterized with 16.16 fixed-point integer math (zero SSE/AVX/x87).
- **Zero-Overhead Silicon Inspector & Time-Travel Scrubber:** Walks guest `CR3` page tables and diffs live heap RAM (`0x00400000`) directly via `emulator.read_memory()`, while a 10-slot `save_state()` / `restore_state()` ring buffer lets you rewind the entire machine state around `#PF` / `#DE` faults.
- **One-Click Recruiter Auto-Demo:** Runs a 15-second scripted tour (`sysinfo` -> `alloc 16` -> `spawn hog` -> `fault pf` -> `stepBack()` rewind -> recovery) or triggers a crimson framebuffer Kernel Panic (`panic`) with 1-second reboot.

---

## Local Build & Run

### 1. Prerequisites (WSL2 Ubuntu / Linux + Node.js)
```bash
sudo apt update && sudo apt install -y nasm grub-pc-bin grub-common xorriso mtools qemu-system-x86
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain nightly --component rust-src
```

### 2. Fetch `v86` Runtime Assets & Build the Kernel ISO
```bash
./scripts/setup-v86.sh
./scripts/build.sh
```
Optional native QEMU verification:
```bash
./scripts/build.sh --qemu
```

### 3. Launch the Silicon Debugger UI
```bash
cd web
npm install
npm run dev
```

---

## Engineering Trade-Offs (ADR)

1. **Why 32-bit `i686-unknown-none` instead of `x86_64`?**
   `v86` emulates a 32-bit Pentium-class x86 CPU without Long Mode or SSE/AVX. Targeting `i686-unknown-none` with `-Z build-std=core,alloc` produces a clean ELF32 binary verified via `objdump` to contain zero `xmm`/`ymm` or 64-bit instructions, booting identically in QEMU and in-browser WebAssembly.
2. **Why 16.16 Fixed-Point Integer Math for the 3D Torus?**
   Using a `const` 256-entry sine/cosine lookup table and `i32`/`i64` fixed-point shifts avoids `f32`/`f64`, `libm`, and x87 FPU state save/restore during preemptive context switches while sustaining smooth software rasterization inside WASM.
3. **Why Direct `v86` Memory Reads Instead of Dumping RAM over COM1?**
   Streaming raw RAM pages or page tables over an emulated 115200-baud UART would saturate COM1 and stall telemetry. Instead, COM1 carries only compact NDJSON control events (`sched_sample`, `exception`, `paging_ready`, `heap_alloc`), while the UI inspects live guest memory and walks `CR3` page tables directly at zero guest CPU cost via `emulator.read_memory()`.
4. **Why Cap Time-Travel at 10 Snapshots in a Ref Ring Buffer?**
   Each `v86` `save_state()` snapshot captures ~32–40 MiB of guest RAM and device state. Storing `ArrayBuffer`s in a `useRef` ring capped at 10 entries (syncing only lightweight metadata to Zustand) avoids React state cloning overhead and prevents Chrome tab OOMs.
