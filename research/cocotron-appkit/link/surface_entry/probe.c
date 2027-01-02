// SPDX-License-Identifier: Apache-2.0
#define TIROL_SURFACE_ENTRY
#define TIROL_SURFACE_VM_ONLY
#include "../surface.h"
extern int task_create_identity_token(uint32_t, uint32_t *);
extern uint32_t mach_reply_port(void);
extern int mach_port_destroy(uint32_t, uint32_t);
extern long write(int, const void *, size_t);
#define CHECK(x) do { if (!(x)) return __LINE__ + 100; } while (0)

int main(void) {
    uint32_t task = pixel_self(), token = 0;
    CHECK(task);
    struct pixels p = {0};
    if (!allocate_pixels(&p, 64, 128, 4, 0, 0, 0)) return 46;
    CHECK(!task_create_identity_token(task, &token) && token);
    for (unsigned i = 0; i < 40; ++i) {
        CHECK(p.data && p.mapping.entry && p.mapping.length == 32768);
        volatile unsigned char *cpu = plane_base(&p, 0);
        volatile unsigned char *vm = (void *)p.mapping.address;
        CHECK(cpu == vm && !vm[0] && !vm[32767]);
        CHECK(access_pixels(&p, 1, 0, NULL));
        cpu[0] = 77;
        vm[32767] = 19;
        CHECK(access_pixels(&p, 0, 0, NULL));
        CHECK(vm[0] == 77 && cpu[32767] == 19);
        CHECK(claim_pixels(&p.mapping, 0, 4, 0) == 17);
        CHECK(claim_pixels(&p.mapping, task, 4, 0) == 17);
        CHECK(claim_pixels(&p.mapping, p.mapping.entry, 4, 0) == 17);
        CHECK(claim_pixels(&p.mapping, token, 3, 0) == 4);
        CHECK(claim_pixels(&p.mapping, token, 4, 1) == 4);
        CHECK(!claim_pixels(&p.mapping, token, 4, 0));
        CHECK(vm[0] == 77 && cpu[32767] == 19);
        uint32_t old = p.mapping.entry;
        CHECK(!release_pixels(&p));
        CHECK(pixel_charge(old, token, 4, 0) == 0x10000003);
        CHECK(allocate_pixels(&p, 64, 128, 4, 0, 0, 0));
    }
    CHECK(!pixel_drop(task, token));
    CHECK(claim_pixels(&p.mapping, token, 4, 0) == 17);
    CHECK(!release_pixels(&p));
    // Exhaust the namespace after allocation is available. Publication
    // must fail without keeping the only allocation or a self uref.
    uint32_t names[32];
    unsigned count = 0;
    while (count < 32 && (names[count] = mach_reply_port())) ++count;
    CHECK(count && count < 32);
    struct pixel_mapping failed = {0};
    CHECK(map_pixels(&failed, 128) == 6 && !failed.entry && !failed.address);
    while (count) CHECK(!mach_port_destroy(task, names[--count]));
    const struct plane planes[] = {{64,64,1,64,0,4096},{32,32,2,64,4096,2048}};
    CHECK(allocate_420(&p,64,64,6144,0x34323076,planes));
    CHECK(p.mapping.length == 16384 && p.size == 6144);
    CHECK(plane_base(&p,1) == (void *)(p.mapping.address + 4096));
    CHECK(!release_pixels(&p));
    CHECK(!pixel_drop(task, task));
    CHECK(pixel_drop(task, task) == 0x10000003);
    return write(1,"pixels passed\n",14) == 14 ? 37 : 1;
}
