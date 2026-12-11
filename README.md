<div align="center">

```text
██╗  ██╗      ██████╗  █████╗ ██╗   ██╗     ██████╗ ███████╗
╚██╗██╔╝      ██╔══██╗██╔══██╗╚██╗ ██╔╝    ██╔═══██╗██╔════╝
 ╚███╔╝ █████╗██████╔╝███████║ ╚████╔╝     ██║   ██║███████╗
 ██╔██╗ ╚════╝██╔══██╗██╔══██║  ╚██╔╝      ██║   ██║╚════██║
██╔╝ ██╗      ██║  ██║██║  ██║   ██║       ╚██████╔╝███████║
╚═╝  ╚═╝      ╚═╝  ╚═╝╚═╝  ╚═╝   ╚═╝        ╚═════╝ ╚══════╝
```

### A bare-metal 32-bit x86 OS written from scratch in Rust (`no_std`) — booting inside Chrome with a live Silicon Debugger & Hardware Time-Travel.

<p>
  <a href="[https://YOUR-VERCEL-URL.vercel.app](https://YOUR-VERCEL-URL.vercel.app)"><strong>▶ Boot X-Ray OS in Browser (2s)</strong></a>
  &nbsp;·&nbsp;
  <a href="#-the-15-second-tour">15-Second Tour</a>
  &nbsp;·&nbsp;
  <a href="#-under-the-hood">Kernel Internals</a>
  &nbsp;·&nbsp;
  <a href="#-build--run-locally">Build Locally</a>
</p>

<p>
  <img src="[https://img.shields.io/badge/Rust-no__std_%7C_i686-orange?style=flat-square&logo=rust&logoColor=white](https://img.shields.io/badge/Rust-no__std_%7C_i686-orange?style=flat-square&logo=rust&logoColor=white)" alt="Rust no_std" />
  <img src="[https://img.shields.io/badge/Boot-Multiboot2_%2F_GRUB2-22c55e?style=flat-square](https://img.shields.io/badge/Boot-Multiboot2_%2F_GRUB2-22c55e?style=flat-square)" alt="Multiboot2" />
  <img src="[https://img.shields.io/badge/Runtime-v86_WebAssembly-6366f1?style=flat-square&logo=webassembly&logoColor=white](https://img.shields.io/badge/Runtime-v86_WebAssembly-6366f1?style=flat-square&logo=webassembly&logoColor=white)" alt="v86 WASM" />
  <img src="[https://img.shields.io/badge/SSE%2FAVX-0_Instructions-ef4444?style=flat-square](https://img.shields.io/badge/SSE%2FAVX-0_Instructions-ef4444?style=flat-square)" alt="Zero SSE" />
  <a href="./LICENSE"><img src="[https://img.shields.io/badge/License-MIT-blue?style=flat-square](https://img.shields.io/badge/License-MIT-blue?style=flat-square)" alt="MIT License" /></a>
</p>

[![CI](https://github.com/amannarang04/xray-os/actions/workflows/ci.yml/badge.svg?style=flat-square)](https://github.com/amannarang04/xray-os/actions/workflows/ci.yml)

<br />

<!-- Drop a 15-second GIF of the Auto-Demo or a crisp screenshot here -->
<!-- <img src="./docs/demo.gif" alt="X-Ray OS Workbench Live Demo" width="100%" /> -->

> **No Linux underneath. No backend VM. No fake JS terminal.**  
> Your browser downloads a real Multiboot2 `kernel.iso`, boots Ring 0 Rust code on an emulated i686 CPU, and lets you inspect—and rewind—live silicon state.

</div>

---

## ⚡ The 15-Second Tour

Don't just read kernel code—**break it and rewind it live.** Open the app and hit **`Run Auto-Demo`** in the top bar:

1. **0.0s — Bare-Metal Boot:** GRUB2 loads the 32-bit ELF kernel into a `1024×768×32bpp` double-buffered desktop with a working PS/2 mouse, draggable windows, and a **pure-Rust 3D spinning torus** (zero GPU, zero floats).
2. **2.0s — Live RAM Introspection:** The kernel allocates 16 KiB on its custom heap (`0x00400000`). The **Hex Memory Diff** instantly lights up in emerald (`DE AD BE EF`), and the **`CR3` Page-Table Walker** resolves the virtual address straight through the live Page Directory.
3. **4.5s — Preemptive Stress:** Spawns two `cpu_hog` prime-crunching tasks. Watch the **CPU Flamegraph** spike in real time while the 100 Hz PIT scheduler keeps the 3D torus spinning smoothly.
4. **7.5s — Real Hardware Fault:** Deliberately dereferences unmapped memory (`0xC0DE0000`). The CPU throws a real `#PF` (Page Fault), the IDT catches it without triple-faulting, and a crimson marker drops on the timeline.
5. **10.5s — Hardware Time-Travel:** The workbench pauses the CPU and **rewinds the entire VM state** backward in time—letting you inspect the exact registers and RAM right before the crash.

---

## 🏗️ How It Works

Instead of choking the 115200-baud UART with raw memory dumps, X-Ray OS splits observability into two planes:

```mermaid
flowchart LR
    subgraph Kernel["Ring 0 Rust Kernel (i686-unknown-none)"]
        direction TB
        K1["Multiboot2 · GDT · 256-Entry IDT · 8259 PIC"]
        K2["32-bit Paging · 2 MiB Heap · 100 Hz Scheduler"]
        K3["1024×768 Framebuffer · PS/2 Mouse · 3D Torus"]
    end

    subgraph WASM["v86 WebAssembly VM"]
        direction TB
        V1["Emulated i686 CPU + 32 MiB Guest RAM"]
        V2["VM Snapshot Ring Buffer (save_state / restore_state)"]
    end

    subgraph UI["Silicon Debugger Workbench (React + TS)"]
        direction TB
        U1["Live Framebuffer Canvas"]
        U2["Registers · CR3 Page-Table Walker · Hex Diff"]
        U3["CPU Flamegraph + Hardware Time-Travel Scrubber"]
    end

    Kernel -- "kernel.iso" --> WASM
    V1 -- "Direct RAM Read (emulator.read_memory)" --> U2
    Kernel -- "COM1 0x3F8 NDJSON (Control Events)" --> U2
    Kernel -- "250ms sched_sample" --> U3
    V2 -- "10-Snapshot Rewind" --> U3
    UI -- "Two-Way serial0_send" --> Kernel
```

---

## 🔬 Under the Hood

Click any section below to inspect the exact bare-metal implementation details:

<details>
<summary><strong>1. Physical Memory Map (32-bit Identity + High-MMIO)</strong></summary>

<br />

| Physical Address Range | Size | Region |
| :--- | :--- | :--- |
| `0x00000000 – 0x000FFFFF` | `1 MiB` | BIOS, IVT, VGA Text Buffer (`0xB8000`), Reserved |
| `0x00100000 – _kernel_end` | `~200 KiB` | Bare-Metal ELF32 Kernel (`.multiboot`, `.text`, `.rodata`, `.data`, `.bss`) |
| `0x00400000 – 0x00600000` | `2 MiB` | Kernel Heap (coalescing free-list `GlobalAlloc`) |
| `0x00800000 – 0x00C00000` | `4 MiB` | Double-Buffered Framebuffer Backbuffer (`1024×768×32bpp`) |
| `0xFD000000 – 0xFD300000` | `~3 MiB` | Bochs VBE Linear Framebuffer (dynamically mapped via Multiboot2 Tag 8) |

</details>

<details>
<summary><strong>2. Preemptive Context-Switch Stack Frame (IRQ 0 @ 100 Hz)</strong></summary>

<br />

Every 10ms, `boot/isr.asm` saves all general-purpose registers and passes `current_esp` to Rust's `timer_schedule_handler`. Returning a different task's `ESP` switches execution cleanly on `iretd`:

```text
High Addr  +-------------------+
           | EFLAGS (0x0202)   |  <-- Pushed by x86 CPU on IRQ 0
           | CS     (0x0008)   |
           | EIP               |
           +-------------------+
           | Error Code (0)    |  <-- Pushed by ISR stub
           | Vector     (32)   |
           +-------------------+
           | EAX, ECX, EDX...  |  <-- pusha (32 bytes)
Low Addr   | EDI   (<- ESP)    |  <-- Passed to Rust scheduler
           +-------------------+
```

All shared kernel state (`SERIAL`, `VGA`, `HEAP`, `TRACKED_ALLOCS`) is wrapped in `without_interrupts` guards to prevent preemption deadlocks.

</details>

<details>
<summary><strong>3. Interactive Shell & Chaos Commands (PS/2 Keyboard + COM1)</strong></summary>

<br />

| Command | Action |
| :--- | :--- |
| `sysinfo` / `resume` | Prints kernel specs, active `CR3`, heap stats, or portfolio card inside the OS Terminal. |
| `alloc <kb>` / `free <id>` | Allocates/frees real heap memory (`0xDEADBEEF` pattern) to trigger live **Hex Memory Diff** highlights. |
| `ps` / `spawn hog` / `kill <pid>` | Inspects the 8-slot TCB table or spawns/kills preemptive prime-crunching tasks. |
| `fault pf` / `fault div0` | Triggers a real `#PF` (`CR2 = 0xC0DE0000`) or `#DE` exception, caught and recovered by the IDT. |
| `poke <addr> <byte>` | Writes a raw byte directly into safe heap/VGA RAM. |
| `panic` | Halts interrupts, renders a crimson **Kernel Panic (BSOD)** register dump, and enables 1-click reboot. |

</details>

<details>
<summary><strong>4. Key Engineering Trade-offs (ADRs)</strong></summary>

<br />

* **Why 16.16 Fixed-Point Math for the 3D Torus?** Enabling x87/SSE in Ring 0 forces `fxsave`/`fxrstor` on every 100 Hz context switch. Using a `const` 256-entry integer sine LUT keeps context switches tiny and guarantees zero SSE/AVX instructions.
* **Why Direct `v86` RAM Reads over COM1 Dumps?** Streaming raw RAM over 115200-baud UART bottlenecks the guest. Reading guest RAM directly via `emulator.read_memory()` gives zero-overhead 250ms hex diffs and live `CR3` page-table walks.
* **Why Cap Time-Travel at 10 Snapshots?** Each `v86` `save_state()` buffer is ~32–40 MiB. Storing them in a bounded 10-entry `useRef` ring buffer (outside React state) lets GC reclaim old `ArrayBuffer`s cleanly without OOMing the browser tab.

</details>

<details>
<summary><strong>5. Binary & Bare-Metal Verification Audits</strong></summary>

<br />

```bash
# Multiboot2 header check (must exit 0)
grub-file --is-x86-multiboot2 build/kernel.bin

# Confirm zero SSE, AVX, or 64-bit instructions in .text
objdump -d -j .text build/kernel.bin | grep -E "xmm|ymm|zmm|%r[a-z0-9]{2}" || echo "CLEAN_I686_NO_SSE_64BIT"

# Headless QEMU boot & COM1 NDJSON verification
qemu-system-i386 -cdrom build/kernel.iso -nographic -serial mon:stdio -no-reboot
```

</details>

---

## 🚀 Build & Run Locally

**Prerequisites (WSL2 Ubuntu / Linux):**
```bash
sudo apt update && sudo apt install -y nasm grub-pc-bin grub-common xorriso mtools qemu-system-x86
```

**Compile Kernel & Launch Workbench:**
```bash
./scripts/setup-v86.sh          # 1. Download v86 WASM & BIOS binaries
./scripts/build.sh              # 2. Compile Rust kernel -> web/public/os/kernel.iso
cd web && npm install && npm run dev
```

---

## 📄 License

Licensed under the **MIT License** — see [`LICENSE`](./LICENSE) for details.