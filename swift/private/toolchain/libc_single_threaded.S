/* Defines glibc's reserved symbol: it must be a writable external global. */
        .bss
        .globl __libc_single_threaded
        .type __libc_single_threaded, @object
        .size __libc_single_threaded, 1
__libc_single_threaded:
        .zero 1
        .section .note.GNU-stack,"",%progbits
