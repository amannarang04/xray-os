#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
KERNEL_DIR="${ROOT_DIR}/kernel"
TARGET_DIR="${KERNEL_DIR}/target"
ISOFILES_DIR="${TARGET_DIR}/isofiles"
WEB_OS_DIR="${ROOT_DIR}/web/public/os"

# Ensure ~/.cargo/bin is in PATH when invoked from non-login shells
if [[ -d "${HOME}/.cargo/bin" ]]; then
    export PATH="${HOME}/.cargo/bin:${PATH}"
fi

check_tool() {
    local tool="$1"
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "[ERROR] Required tool '${tool}' not found in PATH." >&2
        echo "        On WSL2 Ubuntu, install dependencies with:" >&2
        echo "        sudo apt update && sudo apt install -y nasm grub-pc-bin grub-common xorriso mtools qemu-system-x86" >&2
        exit 1
    fi
}

check_tool nasm
check_tool cargo
check_tool ld
check_tool grub-mkrescue
check_tool xorriso

mkdir -p "${TARGET_DIR}" "${ISOFILES_DIR}/boot/grub" "${WEB_OS_DIR}"

echo "[1/5] Assembling 32-bit Multiboot2 bootstrap & ISR stubs (boot/boot.asm, boot/isr.asm)..."
nasm -f elf32 "${KERNEL_DIR}/boot/boot.asm" -o "${TARGET_DIR}/boot.o"
nasm -f elf32 "${KERNEL_DIR}/boot/isr.asm" -o "${TARGET_DIR}/isr.o"

echo "[2/5] Building bare-metal Rust kernel (i686-unknown-none)..."
(
    cd "${KERNEL_DIR}"
    cargo build --release
)

RUST_LIB="${TARGET_DIR}/i686-unknown-none/release/libxray_kernel.a"
if [[ ! -f "${RUST_LIB}" ]]; then
    echo "[ERROR] Expected staticlib not found at ${RUST_LIB}" >&2
    exit 1
fi

echo "[3/5] Linking ELF32 kernel binary at 0x00100000..."
ld -m elf_i386 -T "${KERNEL_DIR}/linker.ld" -o "${TARGET_DIR}/kernel.bin" \
    "${TARGET_DIR}/boot.o" "${TARGET_DIR}/isr.o" "${RUST_LIB}"

if command -v grub-file >/dev/null 2>&1; then
    if ! grub-file --is-x86-multiboot2 "${TARGET_DIR}/kernel.bin"; then
        echo "[ERROR] kernel.bin failed Multiboot2 header validation!" >&2
        exit 1
    fi
    echo "      Verified Multiboot2 header via grub-file."
fi

echo "[4/5] Building bootable GRUB2 ISO (kernel.iso)..."
cp "${TARGET_DIR}/kernel.bin" "${ISOFILES_DIR}/boot/kernel.bin"
cp "${KERNEL_DIR}/boot/grub.cfg" "${ISOFILES_DIR}/boot/grub/grub.cfg"
grub-mkrescue -o "${TARGET_DIR}/kernel.iso" "${ISOFILES_DIR}"

echo "[5/5] Copying kernel.iso to web/public/os/kernel.iso..."
cp "${TARGET_DIR}/kernel.iso" "${WEB_OS_DIR}/kernel.iso"

ls -lh "${TARGET_DIR}/kernel.bin" "${WEB_OS_DIR}/kernel.iso"
echo "[build] Success! Boot in QEMU with:"
echo "        qemu-system-i386 -cdrom ${WEB_OS_DIR}/kernel.iso -serial stdio -no-reboot"

if [[ "${1:-}" == "--qemu" ]]; then
    check_tool qemu-system-i386
    exec qemu-system-i386 -cdrom "${WEB_OS_DIR}/kernel.iso" -serial stdio -no-reboot
fi
