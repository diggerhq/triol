/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_THREAD_SELF_RESTRICT_H
#define _TIROL_OS_THREAD_SELF_RESTRICT_H
#define os_thread_self_restrict_rwx_is_supported() 0
#define os_thread_self_restrict_rwx_to_rw() ((void)0)
#define os_thread_self_restrict_rwx_to_rx() ((void)0)
#endif
