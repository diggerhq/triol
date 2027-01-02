// SPDX-License-Identifier: Apache-2.0
// Private to the opt-in arm64 CPU surface. Bind to the L04 ABI without
// depending on the spelling of the SDK's mach_vm_* typedefs.
#include <stdint.h>

extern uint32_t pixel_self(void) __asm__("_task_self_trap");
extern int pixel_drop(uint32_t, uint32_t) __asm__("__kernelrpc_mach_port_deallocate_trap");
extern int pixel_allocate(uint32_t, uint64_t *, uint64_t, int) __asm__("_mach_vm_allocate");
extern int pixel_unmap(uint32_t, uint64_t, uint64_t) __asm__("_mach_vm_deallocate");
extern int pixel_publish(uint32_t, uint64_t *, uint64_t, int, uint32_t *, uint32_t)
    __asm__("_mach_make_memory_entry_64");
extern int pixel_charge(uint32_t, uint32_t, int, uint32_t)
    __asm__("_mach_memory_entry_ownership");

struct pixel_mapping {
    uint64_t address, length;
    uint32_t task, entry;
};

static int release_mapping(struct pixel_mapping *m) {
    if (!m->task) return 0;
    int unmap = m->address ? pixel_unmap(m->task, m->address, m->length) : 0;
    int drop = m->entry ? pixel_drop(m->task, m->entry) : 0;
    int self = pixel_drop(m->task, m->task);
    *m = (struct pixel_mapping){0};
    return unmap ? unmap : drop ? drop : self;
}

static int map_pixels(struct pixel_mapping *out, uint64_t bytes) {
    const uint64_t page = 16384;
    if (!bytes || bytes > 2 * page) return 46; // KERN_NOT_SUPPORTED
    struct pixel_mapping m = {
        .length = (bytes + page - 1) & ~(page - 1), .task = pixel_self()
    };
    if (!m.task) return 17;
    // ANYWHERE | PURGABLE. Only use the exact mapping returned by 4800.
    int kr = pixel_allocate(m.task, &m.address, m.length, 3);
    if (!kr) {
        uint64_t length = m.length;
        // VM_PROT_READ | VM_PROT_WRITE | MAP_MEM_VM_SHARE
        kr = pixel_publish(m.task, &length, m.address, 0x400003, &m.entry, 0);
        if (!kr && (!m.entry || length != m.length)) kr = 4;
    }
    if (kr) {
        int cleanup = release_mapping(&m);
        return cleanup ? cleanup : kr;
    }
    *out = m;
    return 0;
}

static int claim_pixels(const struct pixel_mapping *m, uint32_t token, int tag, uint32_t flags) {
    if (!m->entry) return 46;
    if (tag != 4 || flags) return 4;
    // 4902 also accepts self control. This SPI requires a token. F04
    // coalesces every send right for the self task under the same name.
    if (!token || token == UINT32_MAX || token == m->task) return 17;
    return pixel_charge(m->entry, token, tag, flags);
}
