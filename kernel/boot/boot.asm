; X-Ray OS Phase 3 - 32-bit Multiboot2 Bootstrap (NASM)
; Target: i686 Protected Mode (loaded at 0x00100000 by GRUB2)

bits 32

MB2_MAGIC       equ 0xE85250D6
MB2_ARCH_I386   equ 0

section .multiboot
align 8
mb2_header_start:
    dd MB2_MAGIC
    dd MB2_ARCH_I386
    dd (mb2_header_end - mb2_header_start)
    dd (0x100000000 - (MB2_MAGIC + MB2_ARCH_I386 + (mb2_header_end - mb2_header_start)))

    ; Multiboot2 Framebuffer Request Tag (type=5, flags=0, size=20, 1024x768x32)
    align 8
    dw 5
    dw 0
    dd 20
    dd 1024
    dd 768
    dd 32

    ; Required Multiboot2 end tag (type=0, flags=0, size=8)
    align 8
    dw 0
    dw 0
    dd 8
mb2_header_end:

section .bss
align 16
stack_bottom:
    resb 16384                  ; 16 KiB kernel boot stack
stack_top:

section .text
global _start
extern kmain

_start:
    cli                         ; Ensure interrupts remain disabled until IDT is configured

    ; Set up 16-byte aligned kernel stack
    mov esp, stack_top
    and esp, -16
    sub esp, 8                  ; Align so stack is 16-byte aligned right before `call kmain`

    ; Pass Multiboot2 state from GRUB2:
    ;   EAX = 0x36D76289 (Multiboot2 magic)
    ;   EBX = physical address of Multiboot2 Boot Information structure
    push ebx                    ; Arg 2: mbi_addr: u32
    push eax                    ; Arg 1: magic: u32
    call kmain

.hang:
    cli
    hlt
    jmp .hang

section .note.GNU-stack noalloc noexec nowrite progbits
