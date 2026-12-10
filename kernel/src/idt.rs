//! 32-bit Interrupt Descriptor Table (IDT), CPU exception handlers,
//! 100 Hz PIT timer tick handler (IRQ 0), and PS/2 keyboard decoder (IRQ 1).

use core::arch::asm;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::gdt::KERNEL_CODE_SEL;
use crate::io::{cli, hlt, inb, read_cr0, read_cr2, read_cr3, read_eflags};
use crate::mouse;
use crate::pic;
use crate::serial;
use crate::vga::{self, VgaColor};

const IDT_ENTRIES: usize = 256;
const IDT_FLAG_INT_GATE: u8 = 0x8E; // Present | Ring 0 | 32-bit Interrupt Gate

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    zero: u8,
    type_attr: u8,
    offset_high: u16,
}

impl IdtEntry {
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            zero: 0,
            type_attr: 0,
            offset_high: 0,
        }
    }

    fn set_handler(&mut self, handler_addr: u32, selector: u16, type_attr: u8) {
        self.offset_low = (handler_addr & 0xFFFF) as u16;
        self.selector = selector;
        self.zero = 0;
        self.type_attr = type_attr;
        self.offset_high = ((handler_addr >> 16) & 0xFFFF) as u16;
    }
}

#[repr(C, packed)]
struct IdtPointer {
    limit: u16,
    base: u32,
}

/// CPU register state pushed by `isr_common_stub` in `boot/isr.asm`.
#[repr(C)]
pub struct InterruptFrame {
    pub edi: u32,
    pub esi: u32,
    pub ebp: u32,
    pub esp_dummy: u32,
    pub ebx: u32,
    pub edx: u32,
    pub ecx: u32,
    pub eax: u32,
    pub vector: u32,
    pub err_code: u32,
    pub eip: u32,
    pub cs: u32,
    pub eflags: u32,
}

impl InterruptFrame {
    /// Returns the Ring 0 `ESP` right before the CPU pushed the interrupt frame.
    #[inline]
    pub fn pre_interrupt_esp(&self) -> u32 {
        self.esp_dummy.wrapping_add(20)
    }
}

/// Snapshot of 32-bit x86 general-purpose and control registers.
#[derive(Clone, Copy)]
pub struct RegisterSnapshot {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
    pub esi: u32,
    pub edi: u32,
    pub ebp: u32,
    pub esp: u32,
    pub eip: u32,
    pub eflags: u32,
    pub cr0: u32,
    pub cr3: u32,
}

impl RegisterSnapshot {
    const fn zero() -> Self {
        Self {
            eax: 0,
            ebx: 0,
            ecx: 0,
            edx: 0,
            esi: 0,
            edi: 0,
            ebp: 0,
            esp: 0,
            eip: 0,
            eflags: 0,
            cr0: 0,
            cr3: 0,
        }
    }

    pub fn from_frame(frame: &InterruptFrame) -> Self {
        Self {
            eax: frame.eax,
            ebx: frame.ebx,
            ecx: frame.ecx,
            edx: frame.edx,
            esi: frame.esi,
            edi: frame.edi,
            ebp: frame.ebp,
            esp: frame.pre_interrupt_esp(),
            eip: frame.eip,
            eflags: frame.eflags,
            cr0: read_cr0(),
            cr3: read_cr3(),
        }
    }

    /// Captures the live CPU registers at the call site.
    #[inline(never)]
    pub fn capture_live() -> Self {
        let mut regs = [0u32; 9];
        unsafe {
            asm!(
                "mov [{buf} + 0], eax",
                "mov [{buf} + 4], ebx",
                "mov [{buf} + 8], ecx",
                "mov [{buf} + 12], edx",
                "mov [{buf} + 16], esi",
                "mov [{buf} + 20], edi",
                "mov [{buf} + 24], ebp",
                "mov [{buf} + 28], esp",
                "call 2f",
                "2:",
                "pop dword ptr [{buf} + 32]",
                buf = in(reg) regs.as_mut_ptr(),
                options(preserves_flags)
            );
        }
        Self {
            eax: regs[0],
            ebx: regs[1],
            ecx: regs[2],
            edx: regs[3],
            esi: regs[4],
            edi: regs[5],
            ebp: regs[6],
            esp: regs[7],
            eip: regs[8],
            eflags: read_eflags(),
            cr0: read_cr0(),
            cr3: read_cr3(),
        }
    }
}

/// Keystroke event decoded by IRQ 1 for consumption in `kmain`.
#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub scancode: u8,
    pub ch: u8,
}

const KEY_QUEUE_CAP: usize = 64;
static mut KEY_QUEUE: [KeyEvent; KEY_QUEUE_CAP] = [KeyEvent { scancode: 0, ch: 0 }; KEY_QUEUE_CAP];
static KEY_HEAD: AtomicUsize = AtomicUsize::new(0);
static KEY_TAIL: AtomicUsize = AtomicUsize::new(0);

static SHIFT_HELD: AtomicBool = AtomicBool::new(false);
static CAPS_LOCK: AtomicBool = AtomicBool::new(false);

pub static TICKS: AtomicU32 = AtomicU32::new(0);

static SNAPSHOT_READY: AtomicBool = AtomicBool::new(false);
static mut SNAPSHOT_REGS: RegisterSnapshot = RegisterSnapshot::zero();

static mut IDT: [IdtEntry; IDT_ENTRIES] = [IdtEntry::missing(); IDT_ENTRIES];

extern "C" {
    static isr_stub_table: [u32; 48];
    static mut fault_guard_active: u32;
    static mut fault_guard_vector: u32;
    fn fault_guard_call(func: extern "C" fn()) -> u32;
    fn fault_guard_recover();
}

/// Initializes the 256-entry IDT and loads it via `lidt`.
pub fn init() {
    unsafe {
        let idt_ptr = core::ptr::addr_of_mut!(IDT) as *mut IdtEntry;
        for vec in 0..48 {
            let stub = isr_stub_table[vec];
            (*idt_ptr.add(vec)).set_handler(stub, KERNEL_CODE_SEL, IDT_FLAG_INT_GATE);
        }
        let idtr = IdtPointer {
            limit: (core::mem::size_of::<[IdtEntry; IDT_ENTRIES]>() - 1) as u16,
            base: idt_ptr as u32,
        };
        asm!("lidt [{0}]", in(reg) &idtr, options(nostack, preserves_flags));
    }
}

/// Returns current PIT timer ticks (100 Hz = 10ms per tick).
#[inline]
pub fn ticks() -> u32 {
    TICKS.load(Ordering::Relaxed)
}

/// Returns approximate uptime in milliseconds from 100 Hz PIT ticks.
#[inline]
pub fn uptime_ms() -> u32 {
    ticks().saturating_mul(10)
}

/// Pops a pending keyboard event queued by IRQ 1, if available.
pub fn pop_key_event() -> Option<KeyEvent> {
    let tail = KEY_TAIL.load(Ordering::Acquire);
    let head = KEY_HEAD.load(Ordering::Acquire);
    if tail == head {
        return None;
    }
    let evt = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(KEY_QUEUE[tail])) };
    KEY_TAIL.store((tail + 1) % KEY_QUEUE_CAP, Ordering::Release);
    Some(evt)
}

/// Publishes a 1-second register snapshot captured from IRQ 0.
pub fn publish_timer_snapshot(snap: RegisterSnapshot) {
    if !SNAPSHOT_READY.load(Ordering::Relaxed) {
        unsafe {
            core::ptr::write_volatile(core::ptr::addr_of_mut!(SNAPSHOT_REGS), snap);
        }
        SNAPSHOT_READY.store(true, Ordering::Release);
    }
}

/// Takes a pending 1-second IRQ 0 register snapshot if ready.
pub fn take_timer_snapshot() -> Option<RegisterSnapshot> {
    if SNAPSHOT_READY.swap(false, Ordering::AcqRel) {
        let regs = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(SNAPSHOT_REGS)) };
        Some(regs)
    } else {
        None
    }
}

/// Executes `func` under the assembly fault guard so `#DE` / `#PF` / `#GP`
/// emit telemetry and recover cleanly without triple-faulting.
pub fn run_with_fault_guard(func: extern "C" fn()) -> Option<u32> {
    let res = unsafe { fault_guard_call(func) };
    if (res & 0x8000_0000) != 0 {
        Some(res & 0x7FFF_FFFF)
    } else {
        None
    }
}

fn push_key_event(scancode: u8, ch: u8) {
    let head = KEY_HEAD.load(Ordering::Relaxed);
    let next = (head + 1) % KEY_QUEUE_CAP;
    if next != KEY_TAIL.load(Ordering::Acquire) {
        unsafe {
            core::ptr::write_volatile(
                core::ptr::addr_of_mut!(KEY_QUEUE[head]),
                KeyEvent { scancode, ch },
            );
        }
        KEY_HEAD.store(next, Ordering::Release);
    }
}

fn decode_scancode(scancode: u8) -> Option<u8> {
    match scancode {
        0x2A | 0x36 => {
            SHIFT_HELD.store(true, Ordering::Relaxed);
            return None;
        }
        0xAA | 0xB6 => {
            SHIFT_HELD.store(false, Ordering::Relaxed);
            return None;
        }
        0x3A => {
            let prev = CAPS_LOCK.load(Ordering::Relaxed);
            CAPS_LOCK.store(!prev, Ordering::Relaxed);
            return None;
        }
        _ => {}
    }

    if (scancode & 0x80) != 0 {
        return None;
    }

    let shift = SHIFT_HELD.load(Ordering::Relaxed);
    let caps = CAPS_LOCK.load(Ordering::Relaxed);

    const NORMAL: [u8; 58] = [
        0, 27, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', b'-', b'=', 0x08, b'\t',
        b'q', b'w', b'e', b'r', b't', b'y', b'u', b'i', b'o', b'p', b'[', b']', b'\n', 0, b'a',
        b's', b'd', b'f', b'g', b'h', b'j', b'k', b'l', b';', b'\'', b'`', 0, b'\\', b'z', b'x',
        b'c', b'v', b'b', b'n', b'm', b',', b'.', b'/', 0, b'*', 0, b' ',
    ];

    const SHIFTED: [u8; 58] = [
        0, 27, b'!', b'@', b'#', b'$', b'%', b'^', b'&', b'*', b'(', b')', b'_', b'+', 0x08, b'\t',
        b'Q', b'W', b'E', b'R', b'T', b'Y', b'U', b'I', b'O', b'P', b'{', b'}', b'\n', 0, b'A',
        b'S', b'D', b'F', b'G', b'H', b'J', b'K', b'L', b':', b'"', b'~', 0, b'|', b'Z', b'X',
        b'C', b'V', b'B', b'N', b'M', b'<', b'>', b'?', 0, b'*', 0, b' ',
    ];

    let idx = scancode as usize;
    if idx >= NORMAL.len() {
        return None;
    }
    let base = NORMAL[idx];
    if base == 0 {
        return None;
    }

    if base.is_ascii_lowercase() {
        let upper = shift ^ caps;
        Some(if upper { base.to_ascii_uppercase() } else { base })
    } else if shift {
        Some(SHIFTED[idx])
    } else {
        Some(base)
    }
}

fn exception_name(vector: u32) -> &'static str {
    match vector {
        0 => "#DE Divide-by-Zero",
        1 => "#DB Debug",
        2 => "NMI",
        3 => "#BP Breakpoint",
        4 => "#OF Overflow",
        5 => "#BR BOUND Range Exceeded",
        6 => "#UD Invalid Opcode",
        7 => "#NM Device Not Available",
        8 => "#DF Double Fault",
        10 => "#TS Invalid TSS",
        11 => "#NP Segment Not Present",
        12 => "#SS Stack-Segment Fault",
        13 => "#GP General Protection Fault",
        14 => "#PF Page Fault",
        17 => "#AC Alignment Check",
        18 => "#MC Machine Check",
        _ => "#EX CPU Exception",
    }
}

fn emit_exception_frame(frame: &InterruptFrame, cr2: u32, cr3: u32, cr0: u32) {
    let ts_ms = uptime_ms();
    let seq = serial::next_seq();
    let name = exception_name(frame.vector);
    let esp = frame.pre_interrupt_esp();

    serial::with_serial(|port| {
        let _ = write!(
            port,
            "{{\"type\":\"exception\",\"seq\":{},\"ts\":{},\"vector\":{},\"name\":\"{}\",\"err\":{},\"eip\":\"0x{:08x}\",\"esp\":\"0x{:08x}\",\"eax\":\"0x{:08x}\",\"ebx\":\"0x{:08x}\",\"ecx\":\"0x{:08x}\",\"edx\":\"0x{:08x}\",\"esi\":\"0x{:08x}\",\"edi\":\"0x{:08x}\",\"ebp\":\"0x{:08x}\",\"eflags\":\"0x{:08x}\",\"cr0\":\"0x{:08x}\",\"cr2\":\"0x{:08x}\",\"cr3\":\"0x{:08x}\"}}\n",
            seq,
            ts_ms,
            frame.vector,
            serial::JsonEscaped(name),
            frame.err_code,
            frame.eip,
            esp,
            frame.eax,
            frame.ebx,
            frame.ecx,
            frame.edx,
            frame.esi,
            frame.edi,
            frame.ebp,
            frame.eflags,
            cr0,
            cr2,
            cr3
        );
    });

    vga::with_vga(|vga| {
        vga.set_color(VgaColor::LightRed, VgaColor::Black);
        let _ = writeln!(
            vga,
            "[EXCEPTION vec={} ({}) err=0x{:X}] EIP=0x{:08X} ESP=0x{:08X} CR2=0x{:08X} CR3=0x{:08X}",
            frame.vector, name, frame.err_code, frame.eip, esp, cr2, cr3
        );
        vga.set_color(VgaColor::LightGray, VgaColor::Black);
    });
}

/// Master C-ABI ISR/IRQ dispatcher invoked from `boot/isr.asm`.
#[no_mangle]
pub extern "C" fn isr_handler(frame: &mut InterruptFrame) {
    let vec = frame.vector;

    // Hardware IRQs (remapped to 32..47)
    if vec >= 32 && vec < 48 {
        let irq = (vec - 32) as u8;
        match irq {
            // IRQ 0: PIT 100 Hz timer
            0 => {
                let next_ticks = TICKS.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                if next_ticks % 100 == 0 && !SNAPSHOT_READY.load(Ordering::Relaxed) {
                    let snap = RegisterSnapshot::from_frame(frame);
                    unsafe {
                        core::ptr::write_volatile(core::ptr::addr_of_mut!(SNAPSHOT_REGS), snap);
                    }
                    SNAPSHOT_READY.store(true, Ordering::Release);
                }
            }
            // IRQ 1: PS/2 Keyboard
            1 => {
                let scancode = unsafe { inb(0x60) };
                if let Some(ch) = decode_scancode(scancode) {
                    push_key_event(scancode, ch);
                }
            }
            // IRQ 12: PS/2 Auxiliary Mouse
            12 => {
                let byte = unsafe { inb(0x60) };
                mouse::handle_irq_byte(byte);
            }
            _ => {}
        }
        pic::send_eoi(irq);
        return;
    }

    // CPU Exceptions (0..31)
    let cr2 = read_cr2();
    let cr3 = read_cr3();
    let cr0 = read_cr0();
    emit_exception_frame(frame, cr2, cr3, cr0);

    unsafe {
        if core::ptr::read_volatile(core::ptr::addr_of!(fault_guard_active)) != 0 {
            core::ptr::write_volatile(core::ptr::addr_of_mut!(fault_guard_vector), vec);
            frame.eip = fault_guard_recover as *const () as u32;
            return;
        }
    }

    // Unhandled unexpected CPU exception outside fault_guard: halt safely
    vga::with_vga(|vga| {
        vga.set_color(VgaColor::White, VgaColor::Red);
        let _ = writeln!(vga, "[HALT] Fatal unhandled CPU exception. System halted.");
    });
    loop {
        cli();
        hlt();
    }
}
