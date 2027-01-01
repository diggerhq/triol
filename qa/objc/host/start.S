// R05 host harness entry and Darwin-ABI shims (original, Apache-2.0).
// Darwin arm64 passes every variadic argument on the stack, 8-byte slots,
// so each variadic shim hands the callee a pointer to the first slot.
    .text
    .globl _start
_start:
    mov x0, sp
    and sp, x0, #~15
    bl hmain
    mov x8, #94            // exit_group
    svc #0
1:  b 1b

    .globl d_printf
d_printf:                  // printf(fmt, ...)
    mov x1, sp
    b h_vprintf
    .globl d_snprintf
d_snprintf:                // snprintf(buf, n, fmt, ...)
    mov x3, sp
    b h_vsnprintf
    .globl d_asprintf
d_asprintf:                // asprintf(ret, fmt, ...)
    mov x2, sp
    b h_vasprintf
    .globl d_verbose_abort
d_verbose_abort:           // std::__libcpp_verbose_abort(fmt, ...)
    mov x1, sp
    b h_verbose_abort

// Unresolved-import stub template: 16 bytes, copied per import.
//   ldr x9, 8 ; brk #0x81 ; .quad name
    .globl unresolved_tmpl
unresolved_tmpl:
    ldr x9, 1f
    brk #0x81
1:  .quad 0
