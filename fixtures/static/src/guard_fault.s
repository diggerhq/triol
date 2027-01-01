// A04 guard-fault payload (launch 2). Original code written for Tirol.
// Position independent, no data, no SDK, no libc. It never calls write, so it
// cannot produce a DATA record, let alone the success output.
//
// v0: the page immediately below the single 16 KiB stack page is unmapped.
// Probe: round the initial SP up to the stack top, subtract two pages and load.
// That address is the first byte of the guard page and must fault.
// If the load survives (guard mapped), exit with status 80, never 37.

    .text
    .globl _start
_start:
    mov     x9, sp
    mov     x11, #0x3fff
    add     x9, x9, x11
    and     x9, x9, #0xffffffffffffc000   // stack top
    sub     x9, x9, #0x8000               // stack top - 2 pages = guard page start
    ldr     x10, [x9]                     // expected: translation fault at EL0
    mov     x0, #80
    mov     x16, #1
    svc     #0x80
    udf     #0
