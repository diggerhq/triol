// SPDX-License-Identifier: Apache-2.0
typedef unsigned port;
typedef unsigned long long context;
extern port mach_task_self_, task_self_trap(void);
extern int mach_port_allocate(port, unsigned, port *);
extern int mach_port_guard(port, port, context, int);
extern int mach_port_unguard(port, port, context);
extern int mach_port_mod_refs(port, port, unsigned, int);
extern int mach_port_destruct(port, port, int, context);
extern int mach_port_destroy(port, port);
extern int mach_port_insert_right(port, port, port, unsigned);
extern int mach_voucher_deallocate(port);
extern int mach_port_deallocate(port, port);

int main(void) {
    // C04 has no mach_init. Seed the SDK task slot with a real task right.
    port task = mach_task_self_ = task_self_trap(), p = 0;
    const context key = 0xfeedface12345678ULL, wrong = key ^ (1ULL << 50);
    if (!task) return 40;
    for (int i = 0; i < 64; ++i) {
        if (mach_port_allocate(task, 1, &p) || !p) return 41;
        if (!mach_port_guard(0, p, key, 1) || !mach_port_guard(task, task, key, 1)) return 42;
        if (mach_port_guard(task, p, key, 1)) return 43;
        if (!mach_port_guard(task, p, wrong, 1) || !mach_port_unguard(task, p, wrong)) return 44;
        if (!mach_port_destruct(task, p, 0, wrong) || mach_port_destroy(task, p) != 17) return 45;
        if (mach_port_mod_refs(task, p, 1, -1) != 17) return 46;

        // Model the voucher's owned send reference alongside a second copy.
        if (mach_port_insert_right(task, p, p, 20) || mach_port_insert_right(task, p, p, 20)) return 47;
        if (mach_voucher_deallocate(p)) return 48;
        if (mach_port_deallocate(task, p) || mach_port_deallocate(task, p) != 17) return 49;
        if (mach_port_unguard(task, p, key) || !mach_port_unguard(task, p, key)) return 50;
        if (mach_port_mod_refs(task, p, 1, -1)) return 51;
        if (mach_voucher_deallocate(p) != 15 || mach_port_guard(task, p, key, 1) != 15) return 52;
    }
    return 37;
}
