// SPDX-License-Identifier: Apache-2.0
// No ELF TLS slot or rseq area. Both offsets are read as LP64 words.
.data
.p2align 3
.globl ___darling_tsd_slot_offset
___darling_tsd_slot_offset: .quad -1
.globl ___darling_rseq_cpu_id_offset
___darling_rseq_cpu_id_offset: .quad 0

.text
.p2align 2
.globl ___darling_libkernel_init
___darling_libkernel_init:
    // Preserve x0 (callbacks), drop the host-only table in x1.
    mov x1, x2
    mov x2, x3
    mov x3, x4
    b ___libkernel_init

.globl ___darling_kqueue_internal
___darling_kqueue_internal:
    b _kqueue

.globl _sys_thread_get_tsd_base
_sys_thread_get_tsd_base:
    mrs x0, TPIDRRO_EL0
    and x0, x0, #0xfffffffffffffff8
    cbz x0, Lmissing
    ret
Lmissing:
    mov x16, #60000
    b Lunsupported

.macro zero name
.globl \name
\name:
    mov w0, #0
    ret
.endm
zero ___darling_free_host_block
zero _kqueue_close
zero __mach_fork_parent

// Tirol owns queues in the kernel. No host registry, lock or mask to restore.
.macro noop name
.globl \name
\name:
    ret
.endm
noop ___darling_kqueue_fork_prepare
noop ___darling_kqueue_fork_parent
noop ___darling_kqueue_fork_child
noop _kqueue_atfork
noop _kqueue_closed_fd

// Unassigned v0 BSD selectors make each unsupported operation observable.
// Stop even if the kernel resumes with ENOSYS.
.macro unsupported name, selector
.globl \name
\name:
    mov x16, #\selector
    b Lunsupported
.endm
unsupported ___linux_syscall, 60001
#ifndef DROP_SLEEP
unsupported ___darling_nanosleep, 60002
#endif
unsupported _work_interval_instance_alloc, 60003
unsupported _work_interval_instance_clear, 60004
unsupported _work_interval_instance_finish, 60005
unsupported _work_interval_instance_free, 60006
unsupported _work_interval_instance_set_deadline, 60007
unsupported _work_interval_instance_set_finish, 60008
unsupported _work_interval_instance_set_start, 60009
unsupported _work_interval_instance_start, 60010
unsupported _work_interval_instance_update, 60011
Lunsupported:
    svc #0x80
    brk #0x4c04
    b Lunsupported
