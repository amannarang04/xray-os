//! Preemptive Round-Robin Multitasking Scheduler (`MAX_TASKS = 8`, 16 KiB stacks).
//!
//! Invoked on every 100 Hz PIT IRQ 0 via `timer_schedule_handler(current_esp) -> u32`.
//! Tracks per-task CPU tick slices and context switches/sec, emitting a compact
//! `sched_sample` snapshot every 25 ticks (250 ms).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::gdt::KERNEL_CODE_SEL;
use crate::idt::{self, InterruptFrame, RegisterSnapshot};
use crate::io::{cpu_relax, hlt, without_interrupts};
use crate::pic;

pub const MAX_TASKS: usize = 8;
pub const TASK_STACK_SIZE: usize = 16 * 1024; // 16 KiB per task
const MAX_CONCURRENT_HOGS: usize = 3;
const SAMPLE_WINDOW_TICKS: u32 = 25; // 250 ms at 100 Hz

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Unused,
    Ready,
    Running,
}

impl TaskState {
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskState::Unused => "unused",
            TaskState::Ready => "ready",
            TaskState::Running => "running",
        }
    }
}

#[derive(Clone, Copy)]
pub struct TaskControlBlock {
    pub pid: u32,
    pub name: &'static str,
    pub state: TaskState,
    pub esp: u32,
    pub total_ticks: u32,
    pub window_ticks: u32,
    pub quantum: u32,
    pub is_hog: bool,
}

impl TaskControlBlock {
    const fn empty(idx: usize) -> Self {
        Self {
            pid: idx as u32,
            name: "",
            state: TaskState::Unused,
            esp: 0,
            total_ticks: 0,
            window_ticks: 0,
            quantum: 1,
            is_hog: false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TaskSnapshotRow {
    pub pid: u32,
    pub name: &'static str,
    pub state: TaskState,
    pub total_ticks: u32,
}

#[derive(Clone, Copy)]
pub struct SchedSlice {
    pub pid: u32,
    pub name: &'static str,
    pub ticks: u32,
}

#[derive(Clone, Copy)]
pub struct SchedSample {
    pub ticks: u32,
    pub cs_per_sec: u32,
    pub active_pid: u32,
    pub count: usize,
    pub slices: [SchedSlice; MAX_TASKS],
}

impl SchedSample {
    const fn empty() -> Self {
        Self {
            ticks: 0,
            cs_per_sec: 0,
            active_pid: 0,
            count: 0,
            slices: [SchedSlice {
                pid: 0,
                name: "",
                ticks: 0,
            }; MAX_TASKS],
        }
    }
}

#[repr(C, align(16))]
struct TaskStack([u8; TASK_STACK_SIZE]);

// 8 * 16 KiB = 128 KiB static stacks in .bss (slot 0 uses boot stack)
static mut TASK_STACKS: [TaskStack; MAX_TASKS] = [const { TaskStack([0; TASK_STACK_SIZE]) }; MAX_TASKS];
static mut TASKS: [TaskControlBlock; MAX_TASKS] = [
    TaskControlBlock::empty(0),
    TaskControlBlock::empty(1),
    TaskControlBlock::empty(2),
    TaskControlBlock::empty(3),
    TaskControlBlock::empty(4),
    TaskControlBlock::empty(5),
    TaskControlBlock::empty(6),
    TaskControlBlock::empty(7),
];

static mut CURRENT_IDX: usize = 0;
static mut QUANTUM_LEFT: u32 = 3;
static mut WINDOW_TICKS_ELAPSED: u32 = 0;
static mut WINDOW_CONTEXT_SWITCHES: u32 = 0;
static SCHED_INITIALIZED: AtomicBool = AtomicBool::new(false);

static SAMPLE_READY: AtomicBool = AtomicBool::new(false);
static mut PENDING_SAMPLE: SchedSample = SchedSample::empty();

static BG_TELEMETRY_PULSES: AtomicU32 = AtomicU32::new(0);
static HOG_PRIMES_FOUND: AtomicU32 = AtomicU32::new(0);

extern "C" {
    static fault_guard_active: u32;
}

/// Initializes a clean kernel task stack with a synthetic `InterruptFrame`
/// so `iretd` launches `entry` with `IF = 1` (`eflags = 0x202`, `cs = 0x08`).
unsafe fn build_initial_stack(slot: usize, entry: extern "C" fn() -> !) -> u32 {
    let stack_base = core::ptr::addr_of_mut!(TASK_STACKS[slot].0) as usize;
    let stack_top = (stack_base + TASK_STACK_SIZE) & !15;
    let frame_size = core::mem::size_of::<InterruptFrame>();
    let frame_addr = stack_top - frame_size;

    core::ptr::write_bytes(frame_addr as *mut u8, 0, frame_size);
    let frame = &mut *(frame_addr as *mut InterruptFrame);
    frame.vector = 32;
    frame.err_code = 0;
    frame.eip = entry as *const () as u32;
    frame.cs = KERNEL_CODE_SEL as u32;
    frame.eflags = 0x0202; // Reserved bit 1 | IF (Interrupt Enable)

    frame_addr as u32
}

extern "C" fn idle_task_entry() -> ! {
    loop {
        hlt();
    }
}

extern "C" fn bg_telemetry_entry() -> ! {
    loop {
        BG_TELEMETRY_PULSES.fetch_add(1, Ordering::Relaxed);
        hlt();
    }
}

extern "C" fn cpu_hog_entry() -> ! {
    let mut candidate: u32 = 3;
    loop {
        // Tight pure-integer prime-checking loop (no floats, no SSE)
        let mut is_prime = true;
        let mut d: u32 = 2;
        while d.saturating_mul(d) <= candidate {
            if candidate % d == 0 {
                is_prime = false;
                break;
            }
            d += 1;
        }
        if is_prime {
            HOG_PRIMES_FOUND.fetch_add(1, Ordering::Relaxed);
        }
        candidate = candidate.wrapping_add(2);
        if candidate < 3 {
            candidate = 3;
        }
        cpu_relax();
    }
}

/// Initializes the scheduler with PID 0 (`wm_desktop`), PID 1 (`idle`), and PID 2 (`bg_telemetry`).
/// Must be called before `sti()`.
pub fn init() {
    without_interrupts(|| unsafe {
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        for (i, t) in tasks.iter_mut().enumerate() {
            *t = TaskControlBlock::empty(i);
        }

        // PID 0: wm_desktop (runs on boot stack)
        tasks[0] = TaskControlBlock {
            pid: 0,
            name: "wm_desktop",
            state: TaskState::Running,
            esp: 0,
            total_ticks: 0,
            window_ticks: 0,
            quantum: 3,
            is_hog: false,
        };

        // PID 1: idle
        tasks[1] = TaskControlBlock {
            pid: 1,
            name: "idle",
            state: TaskState::Ready,
            esp: build_initial_stack(1, idle_task_entry),
            total_ticks: 0,
            window_ticks: 0,
            quantum: 1,
            is_hog: false,
        };

        // PID 2: bg_telemetry
        tasks[2] = TaskControlBlock {
            pid: 2,
            name: "bg_telemetry",
            state: TaskState::Ready,
            esp: build_initial_stack(2, bg_telemetry_entry),
            total_ticks: 0,
            window_ticks: 0,
            quantum: 1,
            is_hog: false,
        };

        CURRENT_IDX = 0;
        QUANTUM_LEFT = tasks[0].quantum;
        WINDOW_TICKS_ELAPSED = 0;
        WINDOW_CONTEXT_SWITCHES = 0;
        SCHED_INITIALIZED.store(true, Ordering::Release);
    });
}

/// Spawns a new `cpu_hog` worker task (up to 3 concurrent hogs). Returns its PID.
pub fn spawn_cpu_hog() -> Result<u32, &'static str> {
    without_interrupts(|| unsafe {
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        let active_hogs = tasks
            .iter()
            .filter(|t| t.state != TaskState::Unused && t.is_hog)
            .count();
        if active_hogs >= MAX_CONCURRENT_HOGS {
            return Err("Max 3 concurrent cpu_hog tasks reached");
        }

        let slot = tasks
            .iter()
            .position(|t| t.state == TaskState::Unused)
            .ok_or("TCB table full (max 8 tasks)")?;

        let esp = build_initial_stack(slot, cpu_hog_entry);
        tasks[slot] = TaskControlBlock {
            pid: slot as u32,
            name: "cpu_hog",
            state: TaskState::Ready,
            esp,
            total_ticks: 0,
            window_ticks: 0,
            quantum: 3,
            is_hog: true,
        };

        Ok(slot as u32)
    })
}

/// Terminates a spawned `cpu_hog` task by PID (refuses to kill PID 0/1/2).
pub fn kill_task(pid: u32) -> Result<&'static str, &'static str> {
    if pid <= 1 {
        return Err("Refusing to kill protected kernel task (PID 0/1)");
    }
    if pid == 2 {
        return Err("Refusing to kill bg_telemetry (PID 2)");
    }
    let idx = pid as usize;
    if idx >= MAX_TASKS {
        return Err("Invalid PID");
    }

    without_interrupts(|| unsafe {
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        let slot = &mut tasks[idx];
        if slot.state == TaskState::Unused {
            return Err("PID not found or already terminated");
        }
        if idx == CURRENT_IDX {
            return Err("Cannot kill currently executing task");
        }
        let name = slot.name;
        *slot = TaskControlBlock::empty(idx);
        Ok(name)
    })
}

/// Returns the PID of the most recently spawned active `cpu_hog`, if any.
pub fn last_hog_pid() -> Option<u32> {
    without_interrupts(|| unsafe {
        let tasks = &*core::ptr::addr_of!(TASKS);
        tasks
            .iter()
            .rev()
            .find(|t| t.state != TaskState::Unused && t.is_hog)
            .map(|t| t.pid)
    })
}

/// Copies the current task table into `out` and returns the number of active tasks.
pub fn list_tasks(out: &mut [TaskSnapshotRow; MAX_TASKS]) -> usize {
    without_interrupts(|| unsafe {
        let tasks = &*core::ptr::addr_of!(TASKS);
        let mut count = 0usize;
        for t in tasks.iter() {
            if t.state != TaskState::Unused {
                out[count] = TaskSnapshotRow {
                    pid: t.pid,
                    name: t.name,
                    state: t.state,
                    total_ticks: t.total_ticks,
                };
                count += 1;
            }
        }
        count
    })
}

/// Takes a pending 250 ms `sched_sample` emitted by the timer scheduler, if ready.
pub fn take_sched_sample() -> Option<SchedSample> {
    if SAMPLE_READY.swap(false, Ordering::AcqRel) {
        let sample = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(PENDING_SAMPLE)) };
        Some(sample)
    } else {
        None
    }
}

/// Returns `(bg_telemetry_pulses, hog_primes_found)`.
#[allow(dead_code)]
pub fn worker_counters() -> (u32, u32) {
    (
        BG_TELEMETRY_PULSES.load(Ordering::Relaxed),
        HOG_PRIMES_FOUND.load(Ordering::Relaxed),
    )
}

/// Returns the number of currently active tasks in the TCB table.
pub fn active_task_count() -> usize {
    without_interrupts(|| unsafe {
        let tasks = &*core::ptr::addr_of!(TASKS);
        tasks.iter().filter(|t| t.state != TaskState::Unused).count()
    })
}

/// Preemptive PIT Timer (IRQ 0, vector 32) context switch handler called from `boot/isr.asm`.
/// Returns the `ESP` of the task to resume via `popa; add esp, 8; iretd`.
#[no_mangle]
pub extern "C" fn timer_schedule_handler(current_esp: u32) -> u32 {
    let next_ticks = idt::TICKS.fetch_add(1, Ordering::Relaxed).wrapping_add(1);

    unsafe {
        let frame = &*(current_esp as *const InterruptFrame);
        if next_ticks % 100 == 0 {
            let snap = RegisterSnapshot::from_frame(frame);
            idt::publish_timer_snapshot(snap);
        }
    }

    // Send EOI to Master PIC before returning / switching stacks
    pic::send_eoi(0);

    if !SCHED_INITIALIZED.load(Ordering::Acquire) {
        return current_esp;
    }

    unsafe {
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        let curr = CURRENT_IDX;
        tasks[curr].esp = current_esp;
        tasks[curr].total_ticks = tasks[curr].total_ticks.wrapping_add(1);
        tasks[curr].window_ticks = tasks[curr].window_ticks.wrapping_add(1);

        WINDOW_TICKS_ELAPSED = WINDOW_TICKS_ELAPSED.wrapping_add(1);

        // Emit one sched_sample every 25 ticks (250 ms)
        if WINDOW_TICKS_ELAPSED >= SAMPLE_WINDOW_TICKS {
            if !SAMPLE_READY.load(Ordering::Relaxed) {
                let mut sample = SchedSample::empty();
                sample.ticks = next_ticks;
                sample.cs_per_sec = WINDOW_CONTEXT_SWITCHES.saturating_mul(4);
                sample.active_pid = tasks[curr].pid;

                let mut count = 0usize;
                for t in tasks.iter_mut() {
                    if t.state != TaskState::Unused {
                        sample.slices[count] = SchedSlice {
                            pid: t.pid,
                            name: t.name,
                            ticks: t.window_ticks,
                        };
                        count += 1;
                    }
                    t.window_ticks = 0;
                }
                sample.count = count;
                core::ptr::write_volatile(core::ptr::addr_of_mut!(PENDING_SAMPLE), sample);
                SAMPLE_READY.store(true, Ordering::Release);
            } else {
                for t in tasks.iter_mut() {
                    t.window_ticks = 0;
                }
            }
            WINDOW_TICKS_ELAPSED = 0;
            WINDOW_CONTEXT_SWITCHES = 0;
        }

        // Do not switch away while fault_guard is testing an intentional #DE/#PF
        if core::ptr::read_volatile(core::ptr::addr_of!(fault_guard_active)) != 0 {
            return current_esp;
        }

        if QUANTUM_LEFT > 1 {
            QUANTUM_LEFT -= 1;
            return current_esp;
        }

        // Round-robin search for next Ready task
        let mut next = curr;
        for step in 1..=MAX_TASKS {
            let candidate = (curr + step) % MAX_TASKS;
            if tasks[candidate].state == TaskState::Ready {
                next = candidate;
                break;
            }
        }

        if next != curr {
            tasks[curr].state = TaskState::Ready;
            tasks[next].state = TaskState::Running;
            CURRENT_IDX = next;
            QUANTUM_LEFT = tasks[next].quantum.max(1);
            WINDOW_CONTEXT_SWITCHES = WINDOW_CONTEXT_SWITCHES.wrapping_add(1);
            return tasks[next].esp;
        }

        QUANTUM_LEFT = tasks[curr].quantum.max(1);
        current_esp
    }
}
