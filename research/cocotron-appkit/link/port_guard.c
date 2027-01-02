// SPDX-License-Identifier: Apache-2.0
// Darwin arm64 port names are 32 bits, contexts are 64 bits.
typedef unsigned port_t;
extern int _kernelrpc_mach_port_guard_trap(port_t, port_t, unsigned long long, int);
extern int mach_port_deallocate(port_t, port_t);
extern port_t mach_task_self_;

int mach_port_guard(port_t task, port_t name, unsigned long long context, int strict) {
    return _kernelrpc_mach_port_guard_trap(task, name, context, strict);
}

int mach_voucher_deallocate(port_t voucher) {
    return mach_port_deallocate(mach_task_self_, voucher);
}
