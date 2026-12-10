<div align="center">

# ⚡ X-Ray OS Workbench

**A bare-metal 32-bit x86 operating system written from scratch in Rust (`no_std`) that boots inside Chrome via WebAssembly—paired with a live Silicon Debugger, CPU Flamegraph, and Hardware Time-Travel Scrubber.**

[![Live Demo](https://img.shields.io/badge/LIVE_DEMO-Boot_in_Browser-06b6d4?style=for-the-badge&logo=vercel&logoColor=white)](https://YOUR-VERCEL-URL.vercel.app)
[![Rust](https://img.shields.io/badge/Rust-no__std_%7C_i686-ea580c?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![WebAssembly](https://img.shields.io/badge/v86-WebAssembly-6366f1?style=for-the-badge&logo=webassembly&logoColor=white)](https://github.com/copy/v86)
[![React](https://img.shields.io/badge/React_+_TypeScript-Silicon_UI-0ea5e9?style=for-the-badge&logo=react&logoColor=white)](https://react.dev/)

<br />

<!-- Replace this with a 15-second screen recording GIF of the Auto-Demo + Time-Travel Rewind -->
<!-- ![X-Ray OS Demo](./docs/demo.gif) -->

*Zero Linux underneath. Zero SSE/AVX instructions. 100% client-side execution.*

</div>

---

## 🧠 Why This Exists

Most custom OS projects sit in a GitHub repository as raw C/Rust code that no recruiter or engineer will ever compile. **X-Ray OS** solves this by booting a real Multiboot2-compliant 32-bit ELF kernel directly inside the browser (`v86`) and wiring its internal hardware state—page tables, registers, heap allocations, scheduler ticks, and faults—into a live **Silicon & Kernel Inspector**.

Click **Run Auto-Demo** in the top bar to watch the OS boot, allocate physical RAM, stress its preemptive scheduler, trigger a real hardware Page Fault (`#PF`), and **rewind its own execution state** in 15 seconds.

---

## 🏗️ System Architecture

```mermaid
flowchart LR
    subgraph Kernel["Bare-Metal Rust Kernel (i686-unknown-none, no_std)"]
        MB2["Multiboot2 + GDT/IDT"] --> PAGING["32-bit Paging & 2 MiB Heap"]
        PAGING --> SCHED["100 Hz Preemptive Scheduler"]
        SCHED --> GFX["1024×768 Framebuffer + 3D Torus"]
        SCHED --> UART["16550 UART COM1 (0x3F8)"]
    end

    subgraph WASM["Browser Virtual Machine (v86 WebAssembly)"]
        CPU["Emulated 32-bit x86 CPU"]
        RAM["32 MiB Guest RAM + VBE Framebuffer"]
        SNAP["VM State Snapshots (save_state / restore_state)"]
    end

    subgraph UI["React + TypeScript Silicon Workbench"]
        VIEW["Graphical OS Viewport (Canvas)"]
        INSPECT["Registers, CR3 Page-Table Walker & Hex Diff"]
        FLAME["Live CPU Flamegraph"]
        REWIND["Hardware Time-Travel Scrubber (10-Snap Ring)"]
    end

    Kernel -->|Booted as kernel.iso| WASM
    RAM -->|Linear Framebuffer| VIEW
    RAM -->|Direct emulator.read_memory| INSPECT
    UART -->|NDJSON Telemetry Stream| INSPECT
    UART -->|250ms sched_sample| FLAME
    SNAP -->|Rolling 1.5s Snapshots| REWIND
    UI -->|Two-way serial0_send| UART
```

---

## ✨ Core Engineering Highlights

* **Bare-Metal 32-bit Rust Kernel (`no_std`):** Custom Multiboot2 bootstrap (`boot.asm`), flat GDT, 256-entry IDT, 8259 PIC remapping, and 100 Hz PIT timer. Verified via `objdump -d` to contain **zero SSE, AVX, or 64-bit instructions**.
* **32-bit Paging & Live `CR3` Page-Table Walker:** Identity-maps the first 16 MiB plus high-MMIO framebuffer memory (`0xFD000000`). The frontend reads guest RAM directly via `v86` to walk `Linear Addr → Page Directory → Page Table → Physical Frame` live.
* **Graphical Desktop & Fixed-Point 3D Rasterizer:** Double-buffered `1024×768×32bpp` linear framebuffer, PS/2 mouse driver (IRQ 12), overlapping draggable windows, and a pure-Rust **3D wireframe torus** powered by 16.16 fixed-point integer math and a `const` 256-entry trig LUT.
* **Preemptive Round-Robin Multitasking:** Hardware IRQ 0 context-switching across an 8-slot TCB table (`wm_desktop`, `idle`, `bg_telemetry`, and dynamic `cpu_hog` workers) with deadlock-free `without_interrupts` spinlock guards and a live **CPU Flamegraph**.
* **Hardware Time-Travel Scrubber:** Captures full VM state snapshots into a bounded 10-snapshot `ArrayBuffer` ring buffer. Trigger a Page Fault (`#PF`), pause the CPU, and scrub backward in time to inspect the exact **Hex Memory Diff** right before the crash.

---

## 🗺️ Physical Memory Map

| Physical Address Range | Size | Purpose |
| :--- | :--- | :--- |
| `0x00000000 – 0x000FFFFF` | 1 MiB | BIOS, IVT, VGA Text Buffer (`0xB8000`), Reserved |
| `0x00100000 – _kernel_end` | ~200 KiB | Bare-Metal Rust Kernel (`.multiboot`, `.text`, `.rodata`, `.data`, `.bss`) |
| `0x00400000 – 0x00600000` | 2 MiB | Kernel Heap (`GlobalAlloc` coalescing free-list) |
| `0x00800000 – 0x00C00000` | 4 MiB | Double-Buffered Framebuffer Backbuffer (`1024×768×32bpp`) |
| `0xFD000000+` | ~3 MiB | High-MMIO Bochs VBE Linear Framebuffer (dynamically mapped via Multiboot2 Tag 8) |

---

## 🎮 Interactive Shell & Chaos Controls

All commands work via both the **PS/2 Keyboard** inside the OS Terminal and **COM1 Serial** from the Silicon Workbench:

| Command / Chaos Button | What Happens Under the Hood |
| :--- | :--- |
| `Run Auto-Demo` (UI) | Runs a 15-second scripted showcase: `sysinfo` → `alloc 16` → `spawn hog` ×2 → `fault pf` → Time-Travel Rewind → cleanup. |
| `alloc <kb>` / `free <id>` | Allocates real heap pages (filled with `0xDEADBEEF` + ASCII tag) so the **Hex Memory Diff** lights up in emerald/amber. |
| `spawn hog` / `kill <pid>` | Spawns/kills preemptive prime-crunching worker tasks to visibly spike the **CPU Flamegraph** and `CS/sec` counter. |
| `fault pf` / `fault div0` | Triggers a real CPU Page Fault (`CR2 = 0xC0DE0000`) or `#DE` exception; caught by the IDT, logged with registers, and recovered cleanly. |
| `poke <addr> <byte>` | Writes a raw byte directly into safe heap/VGA memory to test live hardware memory diffing. |
| `sysinfo` / `resume` / `ps` | Prints kernel specs, portfolio card, or active TCB task table inside the graphical Terminal. |
| `panic` (BSOD) | Halts interrupts, renders a crimson **Kernel Panic** register dump on the framebuffer, and surfaces a 1-click **Reboot OS** button. |

---

## 📐 Engineering Trade-offs (ADRs)

1. **Why 32-bit `i686` instead of `x86_64`?**
   `v86` emulates a 32-bit x86 CPU. Targeting `i686-unknown-none` with `build-std = ["core", "alloc"]` enables native browser boot in ~2 seconds with zero server-side VM hosting costs.
2. **Why direct `v86` memory reads instead of streaming RAM over COM1?**
   UART COM1 (`115200` baud) would bottleneck on raw memory dumps. Keeping COM1 strictly for lightweight NDJSON control events (`sched_sample`, `exception`, `heap_alloc`) while reading guest RAM directly via `emulator.read_memory()` gives zero-overhead 250ms hex diffs and live `CR3` page-table walks.
3. **Why 16.16 fixed-point math for the 3D Torus?**
   Enabling x87/SSE in a bare-metal kernel requires saving/restoring FPU state (`fxsave`/`fxrstor`) on every IRQ 0 context switch. Fixed-point integer math keeps context switches tiny, fast, and 100% deterministic.
4. **Why cap Time-Travel at 10 snapshots?**
   Each `v86` `save_state()` buffer is ~32–40 MiB. Storing snapshots in a bounded `useRef` ring buffer (dropping old `ArrayBuffer`s for GC) prevents Chrome tab OOMs while keeping instant rewind smooth.

---

## 🚀 Local Build & Development

### Prerequisites (WSL2 Ubuntu / Linux)
```bash
sudo apt update && sudo apt install -y nasm grub-pc-bin grub-common xorriso mtools qemu-system-x86
```

### 1. Download `v86` WASM & BIOS Assets
```bash
./scripts/setup-v86.sh
```

### 2. Compile the Rust Kernel & Build `kernel.iso`
```bash
./scripts/build.sh
# Optional: boot natively in QEMU to inspect COM1 NDJSON output
./scripts/build.sh --qemu
```

### 3. Launch the Silicon Debugger UI
```bash
cd web
npm install
npm run dev
```
Open `http://localhost:5173` and click **Run Auto-Demo**.

---

## 📦 Deployment

The frontend is 100% static (the entire OS runs client-side in WebAssembly). Deploy `web/` directly to **Vercel** or **Cloudflare Pages**—`web/vercel.json` is pre-configured with `application/wasm` and `application/octet-stream` headers for `v86.wasm` and `kernel.iso`.