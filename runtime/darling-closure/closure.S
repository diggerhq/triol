// SPDX-License-Identifier: Apache-2.0
// Tail calls preserve LR, SP and the Darwin x18 platform register.
.text
.p2align 2
.macro forward name, target
.globl \name
\name:
    b \target
.endm

forward _mach_port_type, __kernelrpc_mach_port_type_trap
forward _mach_port_get_attributes, __kernelrpc_mach_port_get_attributes_trap
forward _chmod, ___chmod
forward _fchmod, ___fchmod
forward _rename, ___rename
forward _unlinkat, ___unlinkat
.globl _shm_open
_shm_open:
    mov w2, #0
    tbz w1, #9, 1f
    ldr w2, [sp]
1:  b ___shm_open
forward "_pselect$DARWIN_EXTSN", ___pselect

// On Darwin arm64 the optional mode argument is on the stack.
.globl _openat
_openat:
    mov w3, #0
    tbz w2, #9, 1f
    ldr w3, [sp]
1:  b ___openat

// Unsupported interfaces must not return a plausible result. Distinct
// selectors follow #428's range. If the kernel returns, stop at BRK.
.macro refuse name, number
.globl \name
\name:
    mov x16, #\number
    svc #0x80
    brk #0x4c05
    b \name
.endm
refuse ___darling_sandbox_mark_applied, 60100
refuse ___darling_get_process_responsibility, 60101
refuse _posix_spawnattr_setexceptionports_np, 60102
refuse _posix_spawnattr_setmacpolicyinfo_np, 60103
refuse _getiopolicy_np, 60104
refuse _mach_msg_server_once, 60105
refuse _mach_port_get_context, 60106
refuse _mach_port_set_context, 60107
refuse _mig_dealloc_special_reply_port, 60108
refuse _mig_deallocate, 60109
refuse _mig_get_special_reply_port, 60110
refuse _mig_put_reply_port, 60111
refuse _proc_get_dirty, 60112
refuse _proc_set_dirty, 60113
refuse _proc_track_dirty, 60114
refuse _syscall, 60115
refuse _utimensat, 60116
refuse _posix_spawn_file_actions_addopen, 60117
refuse _posix_spawnattr_setbinpref_np, 60118
