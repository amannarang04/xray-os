//! 16550 UART COM1 (`0x3F8`) serial driver and NDJSON telemetry streaming macros.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::io::{cpu_relax, inb, outb};

/// Base I/O port for COM1 16550 UART.
pub const COM1_PORT: u16 = 0x3F8;

const UART_DATA: u16 = COM1_PORT;
const UART_IER: u16 = COM1_PORT + 1;
const UART_FCR: u16 = COM1_PORT + 2;
const UART_LCR: u16 = COM1_PORT + 3;
const UART_MCR: u16 = COM1_PORT + 4;
const UART_LSR: u16 = COM1_PORT + 5;

const LSR_DATA_READY: u8 = 0x01;
const LSR_THR_EMPTY: u8 = 0x20;

static SERIAL_LOCK: AtomicBool = AtomicBool::new(false);
static TELEMETRY_SEQ: AtomicU32 = AtomicU32::new(1);
static TX_BYTES: AtomicU32 = AtomicU32::new(0);
static RX_BYTES: AtomicU32 = AtomicU32::new(0);

/// Zero-allocation wrapper that formats any `&str` as a valid JSON string content
/// (escaping quotes, backslashes, and control characters).
pub struct JsonEscaped<'a>(pub &'a str);

impl<'a> fmt::Display for JsonEscaped<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0.bytes() {
            match byte {
                b'"' => f.write_str("\\\"")?,
                b'\\' => f.write_str("\\\\")?,
                b'\n' => f.write_str("\\n")?,
                b'\r' => f.write_str("\\r")?,
                b'\t' => f.write_str("\\t")?,
                b if b < 0x20 => write!(f, "\\u{:04x}", b)?,
                b if b <= 0x7E => f.write_char(b as char)?,
                _ => f.write_char('?')?,
            }
        }
        Ok(())
    }
}

pub struct SerialPort;

impl SerialPort {
    /// Configures COM1 (`0x3F8`) for 115200 baud, 8N1, FIFO enabled, polling mode.
    pub fn init(&self) {
        unsafe {
            outb(UART_IER, 0x00); // Disable UART interrupts
            outb(UART_LCR, 0x80); // Enable DLAB to set baud rate divisor
            outb(UART_DATA, 0x01); // Divisor low byte = 1 (115200 baud)
            outb(UART_IER, 0x00); // Divisor high byte = 0
            outb(UART_LCR, 0x03); // 8 bits, no parity, 1 stop bit (DLAB=0)
            outb(UART_FCR, 0xC7); // Enable FIFO, clear TX/RX, 14-byte threshold
            outb(UART_MCR, 0x0B); // IRQs enabled on OUT2, RTS/DTR asserted
        }
    }

    #[inline]
    fn is_transmit_empty(&self) -> bool {
        unsafe { (inb(UART_LSR) & LSR_THR_EMPTY) != 0 }
    }

    #[inline]
    pub fn write_byte(&self, byte: u8) {
        // Guard against stalled hardware with a bounded spin limit, though QEMU/v86 are instant.
        let mut spins = 0u32;
        while !self.is_transmit_empty() && spins < 100_000 {
            cpu_relax();
            spins += 1;
        }
        unsafe {
            outb(UART_DATA, byte);
        }
        TX_BYTES.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn try_read_byte(&self) -> Option<u8> {
        let ready = unsafe { (inb(UART_LSR) & LSR_DATA_READY) != 0 };
        if ready {
            let b = unsafe { inb(UART_DATA) };
            RX_BYTES.fetch_add(1, Ordering::Relaxed);
            Some(b)
        } else {
            None
        }
    }
}

impl Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            self.write_byte(b);
        }
        Ok(())
    }
}

/// Initializes COM1 hardware.
pub fn init() {
    SerialPort.init();
}

/// Polls COM1 for a received byte without blocking.
#[inline]
pub fn try_read_byte() -> Option<u8> {
    SerialPort.try_read_byte()
}

/// Returns total bytes transmitted over COM1 since boot.
#[inline]
pub fn tx_bytes() -> u32 {
    TX_BYTES.load(Ordering::Relaxed)
}

/// Returns total bytes received over COM1 since boot.
#[inline]
pub fn rx_bytes() -> u32 {
    RX_BYTES.load(Ordering::Relaxed)
}

/// Returns and increments the monotonically increasing NDJSON sequence number.
#[inline]
pub fn next_seq() -> u32 {
    TELEMETRY_SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Executes a closure while holding the COM1 lock with interrupts masked so NDJSON lines are emitted atomically.
pub fn with_serial<F, R>(f: F) -> R
where
    F: FnOnce(&mut SerialPort) -> R,
{
    crate::io::without_interrupts(|| {
        while SERIAL_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            cpu_relax();
        }
        let mut port = SerialPort;
        let res = f(&mut port);
        SERIAL_LOCK.store(false, Ordering::Release);
        res
    })
}

#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    with_serial(|port| {
        let _ = port.write_fmt(args);
    });
}

#[doc(hidden)]
pub fn _emit_ndjson_log(ts_ms: u32, level: &str, subsystem: &str, msg: fmt::Arguments) {
    let seq = next_seq();
    with_serial(|port| {
        let _ = write!(
            port,
            "{{\"type\":\"log\",\"seq\":{},\"ts\":{},\"level\":\"{}\",\"subsystem\":\"{}\",\"msg\":\"",
            seq,
            ts_ms,
            JsonEscaped(level),
            JsonEscaped(subsystem)
        );
        struct EscapedWriter<'a>(&'a mut SerialPort);
        impl<'a> Write for EscapedWriter<'a> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                write!(self.0, "{}", JsonEscaped(s))
            }
        }
        let mut ew = EscapedWriter(port);
        let _ = ew.write_fmt(msg);
        let _ = port.write_str("\"}\n");
    });
}

/// Prints raw text to COM1.
#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => ($crate::serial::_print(format_args!($($arg)*)));
}

/// Prints raw line to COM1.
#[macro_export]
macro_rules! serial_println {
    () => ($crate::serial_print!("\n"));
    ($($arg:tt)*) => ($crate::serial_print!("{}\n", format_args!($($arg)*)));
}

/// Emits a structured NDJSON `log` telemetry frame over COM1.
#[macro_export]
macro_rules! telemetry_log {
    ($ts:expr, $level:expr, $subsystem:expr, $($arg:tt)*) => {
        $crate::serial::_emit_ndjson_log($ts, $level, $subsystem, format_args!($($arg)*))
    };
}

/// Emits an atomic NDJSON telemetry frame using a `SerialPort` closure.
#[macro_export]
macro_rules! telemetry_frame {
    ($ts:expr, $event_type:expr, $body_fmt:expr $(, $arg:expr)*) => {{
        let seq = $crate::serial::next_seq();
        $crate::serial::with_serial(|port| {
            use core::fmt::Write;
            let _ = write!(
                port,
                "{{\"type\":\"{}\",\"seq\":{},\"ts\":{},",
                $event_type, seq, $ts
            );
            let _ = write!(port, $body_fmt $(, $arg)*);
            let _ = port.write_str("}\n");
        });
    }};
}
