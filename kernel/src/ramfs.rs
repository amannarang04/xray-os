//! Deadlock-free Kernel In-Memory Filesystem (`RAMFS`).
//!
//! Backed by `alloc` (`Vec` / `String` on the 2 MiB kernel heap) with strict
//! capacity bounds (max 32 files, max 4 KiB per file) and guarded by an
//! interrupt-safe spinlock (`without_interrupts`).

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::{cpu_relax, without_interrupts};

pub const MAX_FILES: usize = 32;
pub const MAX_FILE_BYTES: usize = 4096;
pub const MAX_NAME_BYTES: usize = 48;

struct RamFile {
    name: String,
    data: Vec<u8>,
}

static RAMFS_LOCK: AtomicBool = AtomicBool::new(false);
static mut FILES: Option<Vec<RamFile>> = None;

fn with_ramfs<F, R>(f: F) -> R
where
    F: FnOnce(&mut Vec<RamFile>) -> R,
{
    without_interrupts(|| {
        while RAMFS_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            cpu_relax();
        }
        let res = unsafe {
            let slot = &mut *core::ptr::addr_of_mut!(FILES);
            if slot.is_none() {
                *slot = Some(Vec::new());
            }
            f(slot.as_mut().unwrap())
        };
        RAMFS_LOCK.store(false, Ordering::Release);
        res
    })
}

fn validate_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Filename cannot be empty");
    }
    if name.len() > MAX_NAME_BYTES {
        return Err("Filename exceeds 48 bytes");
    }
    if name.bytes().any(|b| b == b'/' || b == b'\\' || b <= 0x20 || b > 0x7E) {
        return Err("Invalid character in filename");
    }
    Ok(())
}

/// Initializes `RAMFS` (after `heap::init()`) and pre-populates 3 boot files.
pub fn init() {
    with_ramfs(|files| {
        files.clear();
        files.push(RamFile {
            name: String::from("README.txt"),
            data: Vec::from(
                b"X-Ray OS RAMFS (In-Memory Filesystem)\nCommands: ls, cat <file>, touch <file>, write <file> <text>, rm <file>\nOther:    sysinfo, resume, ps, fault pf, alloc <kb>, free <id>, regs\n"
                    .as_slice(),
            ),
        });
        files.push(RamFile {
            name: String::from("kernel.conf"),
            data: Vec::from(
                b"arch=i686\npaging=32bit_identity_mmio\nscheduler=100hz_preemptive_rr\nfb=1024x768x32\n"
                    .as_slice(),
            ),
        });
        files.push(RamFile {
            name: String::from("changelog.txt"),
            data: Vec::from(
                b"v1.0: Multiboot2, 32-bit Paging, 3D Torus, Time-Travel, RAMFS\n"
                    .as_slice(),
            ),
        });
    });
}

/// Returns `(name, size_bytes)` for all files currently in `RAMFS`.
pub fn list() -> Vec<(String, usize)> {
    with_ramfs(|files| {
        let mut out = Vec::with_capacity(files.len());
        for f in files.iter() {
            out.push((f.name.clone(), f.data.len()));
        }
        out
    })
}

/// Reads a copy of `name`'s contents, or `None` if the file does not exist.
pub fn read(name: &str) -> Option<Vec<u8>> {
    with_ramfs(|files| {
        files
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.data.clone())
    })
}

/// Creates an empty file if it does not exist. Returns `(size, created_new)`.
pub fn touch(name: &str) -> Result<(usize, bool), &'static str> {
    validate_name(name)?;
    with_ramfs(|files| {
        if let Some(existing) = files.iter().find(|f| f.name == name) {
            return Ok((existing.data.len(), false));
        }
        if files.len() >= MAX_FILES {
            return Err("RAMFS full (max 32 files)");
        }
        files.push(RamFile {
            name: String::from(name),
            data: Vec::new(),
        });
        Ok((0, true))
    })
}

/// Creates or overwrites `name` with `content` (max 4 KiB). Returns byte size written.
pub fn write(name: &str, content: &[u8]) -> Result<usize, &'static str> {
    validate_name(name)?;
    if content.len() > MAX_FILE_BYTES {
        return Err("File content exceeds 4096 byte limit");
    }
    with_ramfs(|files| {
        if let Some(existing) = files.iter_mut().find(|f| f.name == name) {
            existing.data.clear();
            existing.data.extend_from_slice(content);
            return Ok(existing.data.len());
        }
        if files.len() >= MAX_FILES {
            return Err("RAMFS full (max 32 files)");
        }
        files.push(RamFile {
            name: String::from(name),
            data: Vec::from(content),
        });
        Ok(content.len())
    })
}

/// Deletes `name` from `RAMFS`. Returns the previous byte size of the deleted file.
pub fn remove(name: &str) -> Result<usize, &'static str> {
    validate_name(name)?;
    with_ramfs(|files| {
        let pos = files
            .iter()
            .position(|f| f.name == name)
            .ok_or("File not found")?;
        let removed = files.remove(pos);
        Ok(removed.data.len())
    })
}
