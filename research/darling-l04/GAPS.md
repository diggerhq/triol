# I02-1 · arm64 link gaps

Darling `2e20fd3dfb6c` · 789 L04 exports. Each link keeps the other I02 inputs fixed.

| Dylib | L04 link | Kernel gaps | Private imports |
|---|---|---:|---:|
| libsystem_c | failed | 43 | 3 |
| libsystem_pthread | failed | 21 | 4 |
| libsystem_malloc | failed | 16 | 5 |
| libsystem_platform | failed | 12 | 2 |
| libdispatch | failed | 56 | 5 |
| libdyld | failed | 19 | 0 |
| libsystem_info | failed | 14 | 0 |
| libsystem_blocks | linked (flat) | 0 | 0 |
| libxpc | failed | 12 | 0 |
| libobjc.A | failed | 7 | 2 |
| libSystem.B | failed | 11 | 7 |

## Ranked imports

The Apps column counts distinct E04 applications by exact name. Private imports can also be kernel gaps. Failed links use the control image. Flat lookups have no kernel ordinal.

### libsystem_c

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 24 | `_unlink` |
| Kernel gap | 19 | `_mach_timebase_info` |
| Kernel gap | 17 | `_rmdir` |
| Kernel gap | 13 | `_kill` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 12 | `_mmap` |
| Kernel gap | 11 | `_munmap` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 9 | `_ioctl` |
| Kernel gap | 8 | `_getrlimit` |
| Kernel gap | 7 | `_setrlimit` |
| Kernel gap | 6 | `_execve` |
| Kernel gap | 6 | `_mach_host_self` |
| Kernel gap | 5 | `_posix_spawnattr_destroy` |
| Kernel gap | 5 | `_posix_spawnattr_init` |
| Kernel gap | 5 | `_posix_spawnattr_setflags` |
| Kernel gap | 4 | `_posix_spawn` |
| Kernel gap | 4 | `_posix_spawn_file_actions_adddup2` |
| Kernel gap | 4 | `_posix_spawn_file_actions_destroy` |
| Kernel gap | 4 | `_posix_spawn_file_actions_init` |
| Kernel gap | 2 | `_bootstrap_port` |
| Kernel gap | 2 | `_posix_spawn_file_actions_addclose` |
| Kernel gap | 2 | `_posix_spawn_file_actions_addinherit_np` |
| Kernel gap | 2 | `_proc_name` |
| Kernel gap | 1 | `_posix_spawnattr_setsigdefault` |
| Kernel gap | 1 | `_posix_spawnattr_setsigmask` |
| Kernel gap | 1 | `_setpriority` |
| Kernel gap | 0 | `___commpage_gettimeofday` |
| Kernel gap | 0 | `___darling_nanosleep` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `__get_cpu_capabilities` |
| Kernel gap | 0 | `__os_alloc_once_table` |
| Kernel gap | 0 | `_abort_with_payload` |
| Kernel gap | 0 | `_fcntl$NOCANCEL` |
| Kernel gap | 0 | `_mach_approximate_time` |
| Kernel gap | 0 | `_mach_boottime_usec` |
| Kernel gap | 0 | `_mach_continuous_approximate_time` |
| Kernel gap | 0 | `_open$NOCANCEL` |
| Kernel gap | 0 | `_open_dprotected_np` |
| Kernel gap | 0 | `_openat$NOCANCEL` |
| Kernel gap | 0 | `_sigsuspend` |
| Kernel gap | 0 | `_sigsuspend$NOCANCEL` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Private | 0 | `___darling_nanosleep` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libsystem_pthread

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 12 | `_mmap` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 8 | `_getrlimit` |
| Kernel gap | 6 | `_mach_host_self` |
| Kernel gap | 5 | `_mach_thread_self` |
| Kernel gap | 4 | `_mach_port_mod_refs` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 2 | `_vm_page_mask` |
| Kernel gap | 0 | `___darling_rseq_cpu_id_offset` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `___linux_syscall` |
| Kernel gap | 0 | `___syscall_logger` |
| Kernel gap | 0 | `__os_alloc_once_table` |
| Kernel gap | 0 | `__os_xbs_chrooted` |
| Kernel gap | 0 | `__thread_set_tsd_base` |
| Kernel gap | 0 | `_abort_with_reason` |
| Kernel gap | 0 | `_posix_spawnattr_get_qos_clamp_np` |
| Kernel gap | 0 | `_posix_spawnattr_set_qos_clamp_np` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Kernel gap | 0 | `_thread_destruct_special_reply_port` |
| Private | 0 | `___darling_rseq_cpu_id_offset` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `___linux_syscall` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libsystem_malloc

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 19 | `_mach_timebase_info` |
| Kernel gap | 13 | `_kill` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 2 | `_vm_page_mask` |
| Kernel gap | 0 | `___darling_free_host_block` |
| Kernel gap | 0 | `___darling_rseq_cpu_id_offset` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `___linux_syscall` |
| Kernel gap | 0 | `_kdebug_trace` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Kernel gap | 0 | `_thread_switch` |
| Kernel gap | 0 | `_vm_kernel_page_mask` |
| Kernel gap | 0 | `_vm_kernel_page_shift` |
| Kernel gap | 0 | `_vm_kernel_page_size` |
| Kernel gap | 0 | `_vm_page_shift` |
| Private | 0 | `___darling_free_host_block` |
| Private | 0 | `___darling_rseq_cpu_id_offset` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `___linux_syscall` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libsystem_platform

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 19 | `_mach_timebase_info` |
| Kernel gap | 13 | `_fcntl` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 8 | `_getrlimit` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `___libkernel_platform_init` |
| Kernel gap | 0 | `__os_alloc_once_table` |
| Kernel gap | 0 | `_semaphore_signal` |
| Kernel gap | 0 | `_semaphore_wait` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Kernel gap | 0 | `_thread_switch` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libdispatch

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 19 | `_mach_timebase_info` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 11 | `_munmap` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 6 | `_mach_host_self` |
| Kernel gap | 4 | `_mach_error_string` |
| Kernel gap | 4 | `_mach_port_mod_refs` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 3 | `_NDR_record` |
| Kernel gap | 2 | `_mach_port_request_notification` |
| Kernel gap | 2 | `_vm_page_mask` |
| Kernel gap | 1 | `_mach_msg_destroy` |
| Kernel gap | 1 | `_mach_port_destruct` |
| Kernel gap | 1 | `_voucher_mach_msg_set` |
| Kernel gap | 0 | `___darling_kqueue_internal` |
| Kernel gap | 0 | `___darling_rseq_cpu_id_offset` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `___linux_syscall` |
| Kernel gap | 0 | `_fcntl$NOCANCEL` |
| Kernel gap | 0 | `_guarded_open_np` |
| Kernel gap | 0 | `_kdebug_trace` |
| Kernel gap | 0 | `_mach_eventlink_associate` |
| Kernel gap | 0 | `_mach_eventlink_create` |
| Kernel gap | 0 | `_mach_eventlink_destroy` |
| Kernel gap | 0 | `_mach_eventlink_disassociate` |
| Kernel gap | 0 | `_mach_eventlink_signal` |
| Kernel gap | 0 | `_mach_eventlink_signal_wait_until` |
| Kernel gap | 0 | `_mach_eventlink_wait_until` |
| Kernel gap | 0 | `_mach_get_times` |
| Kernel gap | 0 | `_mach_port_construct` |
| Kernel gap | 0 | `_open$NOCANCEL` |
| Kernel gap | 0 | `_proc_importance_assertion_begin_with_msg` |
| Kernel gap | 0 | `_proc_importance_assertion_complete` |
| Kernel gap | 0 | `_semaphore_signal` |
| Kernel gap | 0 | `_semaphore_timedwait` |
| Kernel gap | 0 | `_semaphore_wait` |
| Kernel gap | 0 | `_sigsuspend$NOCANCEL` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Kernel gap | 0 | `_thread_destruct_special_reply_port` |
| Kernel gap | 0 | `_thread_switch` |
| Kernel gap | 0 | `_work_interval_copy_port` |
| Kernel gap | 0 | `_work_interval_create` |
| Kernel gap | 0 | `_work_interval_destroy` |
| Kernel gap | 0 | `_work_interval_get_flags_from_port` |
| Kernel gap | 0 | `_work_interval_instance_alloc` |
| Kernel gap | 0 | `_work_interval_instance_clear` |
| Kernel gap | 0 | `_work_interval_instance_finish` |
| Kernel gap | 0 | `_work_interval_instance_free` |
| Kernel gap | 0 | `_work_interval_instance_set_deadline` |
| Kernel gap | 0 | `_work_interval_instance_set_finish` |
| Kernel gap | 0 | `_work_interval_instance_set_start` |
| Kernel gap | 0 | `_work_interval_instance_start` |
| Kernel gap | 0 | `_work_interval_instance_update` |
| Kernel gap | 0 | `_work_interval_join` |
| Kernel gap | 0 | `_work_interval_join_port` |
| Kernel gap | 0 | `_work_interval_leave` |
| Private | 0 | `___darling_kqueue_internal` |
| Private | 0 | `___darling_rseq_cpu_id_offset` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `___linux_syscall` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libdyld

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 25 | `_open` |
| Kernel gap | 24 | `_unlink` |
| Kernel gap | 13 | `_fcntl` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 12 | `_mmap` |
| Kernel gap | 11 | `_munmap` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 9 | `_ioctl` |
| Kernel gap | 6 | `_mach_port_allocate` |
| Kernel gap | 6 | `_mach_port_insert_right` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 2 | `_mach_port_request_notification` |
| Kernel gap | 1 | `_mach_msg_destroy` |
| Kernel gap | 1 | `_mach_port_destruct` |
| Kernel gap | 0 | `_csr_check` |
| Kernel gap | 0 | `_mach_port_construct` |
| Kernel gap | 0 | `_mach_task_is_self` |
| Kernel gap | 0 | `_proc_regionfilename` |
| Kernel gap | 0 | `_vm_kernel_page_mask` |

### libsystem_info

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 25 | `_open` |
| Kernel gap | 19 | `_mach_timebase_info` |
| Kernel gap | 13 | `_fcntl` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 12 | `_mmap` |
| Kernel gap | 11 | `_munmap` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 9 | `_ioctl` |
| Kernel gap | 6 | `___darwin_check_fd_set_overflow` |
| Kernel gap | 6 | `_mach_port_allocate` |
| Kernel gap | 4 | `_mach_port_mod_refs` |
| Kernel gap | 2 | `_bootstrap_port` |
| Kernel gap | 1 | `_mach_msg_destroy` |
| Kernel gap | 1 | `_mach_port_extract_right` |

### libxpc

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 25 | `_open` |
| Kernel gap | 13 | `_kill` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 6 | `_mach_port_allocate` |
| Kernel gap | 6 | `_mach_port_insert_right` |
| Kernel gap | 4 | `_mach_port_mod_refs` |
| Kernel gap | 2 | `_bootstrap_port` |
| Kernel gap | 1 | `_mach_msg_destroy` |
| Kernel gap | 1 | `_mach_port_unguard` |
| Kernel gap | 0 | `_abort_with_reason` |
| Kernel gap | 0 | `_mach_port_get_refs` |

### libobjc.A

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 25 | `_open` |
| Kernel gap | 13 | `_mach_task_self_` |
| Kernel gap | 10 | `_mach_port_deallocate` |
| Kernel gap | 4 | `_vm_page_size` |
| Kernel gap | 0 | `___darling_tsd_slot_offset` |
| Kernel gap | 0 | `_abort_with_reason` |
| Kernel gap | 0 | `_sys_thread_get_tsd_base` |
| Private | 0 | `___darling_tsd_slot_offset` |
| Private | 0 | `_sys_thread_get_tsd_base` |

### libSystem.B

| Category | Apps | Symbol |
|---|---:|---|
| Kernel gap | 0 | `___darling_kqueue_fork_child` |
| Kernel gap | 0 | `___darling_kqueue_fork_parent` |
| Kernel gap | 0 | `___darling_kqueue_fork_prepare` |
| Kernel gap | 0 | `___darling_libkernel_init` |
| Kernel gap | 0 | `___libkernel_init_late` |
| Kernel gap | 0 | `__mach_fork_child` |
| Kernel gap | 0 | `__mach_fork_parent` |
| Kernel gap | 0 | `_kdebug_trace` |
| Kernel gap | 0 | `_kqueue_atfork` |
| Kernel gap | 0 | `_kqueue_close` |
| Kernel gap | 0 | `_kqueue_closed_fd` |
| Private | 0 | `___darling_kqueue_fork_child` |
| Private | 0 | `___darling_kqueue_fork_parent` |
| Private | 0 | `___darling_kqueue_fork_prepare` |
| Private | 0 | `___darling_libkernel_init` |
| Private | 0 | `_kqueue_atfork` |
| Private | 0 | `_kqueue_close` |
| Private | 0 | `_kqueue_closed_fd` |
