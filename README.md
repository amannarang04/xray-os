# X-Ray OS Workbench

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg?style=flat-square)](./LICENSE)
[![Target: i686-unknown-none](https://img.shields.io/badge/Target-i686--unknown--none-orange.svg?style=flat-square)](https://doc.rust-lang.org/nightly/rustc/platform-support.html)
[![Boot: Multiboot2](https://img.shields.io/badge/Boot-Multiboot2%20%2F%20GRUB2-green.svg?style=flat-square)](https://www.gnu.org/software/grub/manual/multiboot2/multiboot.html)
[![Live Demo](https://img.shields.io/badge/Demo-Boot%20in%20Browser-06b6d4.svg?style=flat-square)](https://YOUR-VERCEL-URL.vercel.app)

A bare-metal 32-bit x86 (`i686`) operating system kernel written in `no_std` Rust that boots directly inside Chrome via `v86` (WebAssembly), paired with a real-time silicon debugger, live `CR3` page-table walker, CPU flamegraph, and hardware state time-travel scrubber.

---

## Technical Specification

| Parameter | Specification |
| :--- | :--- |
| **Target ISA / ABI** | 32-bit x86 (`i686-unknown-none`), System V i386, zero SSE/AVX/x87 |
| **Boot Protocol** | Multiboot2 (`0xE85250D6`) via GRUB2, 8-byte aligned header |
| **Memory Model** | 2-level 32-bit Paging (4 KiB frames), 16 MiB identity map + dynamic high-MMIO |
| **Heap Allocator** | 2 MiB coalescing free-list `GlobalAlloc` (`0x00400000..0x00600000`) |
| **Multitasking** | Preemptive Round-Robin on PIT IRQ 0 (100 Hz), 8-slot TCB, 16 KiB kernel stacks |
| **Graphics & Input** | Double-buffered `1024×768×32bpp` VBE framebuffer, PS/2 Keyboard (IRQ 1) & Mouse (IRQ 12) |
| **Telemetry Transport** | Dual-path: 16550 UART COM1 (`0x3F8`, 115200 8N1 NDJSON) + direct `v86` RAM introspection |

---

## System Architecture

```mermaid
flowchart LR
    subgraph Kernel["Ring 0 Rust Kernel (i686-unknown-none)"]
        BOOT["boot.asm (Multiboot2)"] --> CORE["GDT / IDT / 8259 PIC / PIT 100Hz"]
        CORE --> MEM["Frame Allocator + 32-bit Paging + Heap"]
        CORE --> SCHED["Preemptive Scheduler (IRQ 0)"]
        SCHED --> WM["Compositor + Fixed-Point 3D Torus"]
        SCHED --> UART["COM1 16550 UART (0x3F8)"]
    end

    subgraph V86["v86 WebAssembly Emulator"]
        CPU["Emulated i686 CPU"]
        RAM["32 MiB Guest RAM + VBE FB"]
        STATE["save_state() / restore_state()"]
    end

    subgraph UI["React + TypeScript Workbench"]
        CANVAS["VGA / Framebuffer Viewport"]
        SILICON["Registers, CR3 Walker & Hex Diff"]
        FLAME["CPU Flamegraph"]
        SCRUB["10-Snapshot Time-Travel Scrubber"]
    end

    Kernel -->|kernel.iso| V86
    RAM -->|Linear FB| CANVAS
    RAM -->|emulator.read_memory| SILICON
    UART -->|NDJSON Control Frames| SILICON
    UART -->|250ms sched_sample| FLAME
    STATE -->|1.5s Rolling Buffer| SCRUB
    UI -->|serial0_send| UART
```

---

## Kernel Internals

### 1. Physical Memory Layout
```text
0x00000000 - 0x000FFFFF  (1 MiB)   BIOS, IVT, VGA Text Buffer (0xB8000), Reserved
0x00100000 - _kernel_end (~200 KiB) ELF32 Kernel (.multiboot, .text, .rodata, .data, .bss)
0x00400000 - 0x00600000  (2 MiB)   Kernel Heap (GlobalAlloc)
0x00800000 - 0x00C00000  (4 MiB)   Dedicated Framebuffer Backbuffer (1024x768x32)
0xFD000000 - 0xFD300000  (3 MiB)   Bochs VBE Linear Framebuffer (mapped via Multiboot2 Tag 8)
```

### 2. Preemptive Context Switch Frame (`IRQ 0`)
On every 100 Hz PIT tick, `boot/isr.asm` constructs a deterministic stack frame before invoking `timer_schedule_handler(current_esp: u32) -> u32`. Returning a new `ESP` transparently switches execution contexts on `iretd`:

```text
High Address  +------------------+
              | EFLAGS (0x0202)  |  <-- Pushed by x86 CPU on interrupt
              | CS     (0x0008)  |
              | EIP              |
              +------------------+
              | Error Code (0)   |  <-- Pushed by ISR stub
              | Vector     (32)  |
              +------------------+
              | EAX, ECX, EDX... |  <-- Pushed by pusha (32 bytes)
Low Address   | EDI (ESP ->)     |  <-- Passed as current_esp to Rust scheduler
              +------------------+
```

All shared kernel structures (`SERIAL`, `VGA`, `HEAP`, `TRACKED_ALLOCS`) are guarded via `without_interrupts(|| ...)` to prevent IRQ 0 preemption deadlocks.

### 3. Dual-Path Introspection Protocol
Streaming raw memory dumps over 115200-baud UART bottlenecks the guest. X-Ray OS splits observability into two planes:
* **Control Plane (COM1 `0x3F8` NDJSON):** Lightweight events only (`boot`, `paging_ready`, `fb_ready`, `heap_alloc`, `heap_free`, `exception`, `reg_snapshot`, and 250ms aggregated `sched_sample`).
* **Data Plane (Direct `v86` RAM Read):** The frontend polls `emulator.read_memory(physAddr, len)` directly to power the 250ms **Hex Memory Diff** and the live 2-level **CR3 Page-Table Walker** (`vaddr >> 22` -> PDE -> `(vaddr >> 12) & 0x3FF` -> PTE -> Physical Frame).

---

## Verification & Binary Audits

The build pipeline enforces strict bare-metal invariants before generating `kernel.iso`:

```bash
# 1. Verify Multiboot2 header compliance (must exit 0)
grub-file --is-x86-multiboot2 build/kernel.bin

# 2. Audit .text for zero SSE, AVX, or 64-bit instructions
objdump -d -j .text build/kernel.bin | grep -E "xmm|ymm|zmm|%r[a-z0-9]{2}" || echo "CLEAN_I686_NO_SSE_64BIT"

# 3. Headless QEMU boot & COM1 telemetry verification
qemu-system-i386 -cdrom build/kernel.iso -nographic -serial mon:stdio -no-reboot
```

---

## Engineering Trade-offs & Explicit Non-Goals

* **Fixed-Point 3D Math (16.16 `i32`):** The 3D wireframe torus (`src/torus.rs`) uses a `const` 256-entry integer sine LUT instead of `f32`/`libm`. This avoids enabling x87/SSE and eliminates `fxsave`/`fxrstor` overhead on every context switch.
* **Bounded Time-Travel Ring Buffer:** Each `v86` `save_state()` snapshot is ~32–40 MiB. Snapshots are stored in a 10-entry `useRef` ring buffer (outside React/Zustand state) so old `ArrayBuffer`s are garbage-collected cleanly without OOMing the browser tab.
* **Non-Goals:** Ring 3 userspace isolation, SMP (multi-core APIC), and persistent disk filesystems are intentionally out of scope for v1 to keep the kernel auditable, deterministic, and sub-2-second bootable in WebAssembly.

---

## Local Build & Run

### Prerequisites (WSL2 Ubuntu / Linux)
```bash
sudo apt update && sudo apt install -y nasm grub-pc-bin grub-common xorriso mtools qemu-system-x86
```

### Build & Launch
```bash
# 1. Fetch v86 WASM & BIOS binaries
./scripts/setup-v86.sh

# 2. Compile Rust kernel, audit ELF32, and build web/public/os/kernel.iso
./scripts/build.sh

# 3. Run the Silicon Workbench frontend
cd web && npm install && npm run dev
```

---

## License

This project is licensed under the **MIT License** — see the [LICENSE](./LICENSE) file for details.