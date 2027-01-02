// SPDX-License-Identifier: Apache-2.0
// Signed EL0 wire probe. All requests use the stock C05 Mach traps.
typedef unsigned u32;
typedef unsigned long u64;
#define CHECK(x) do { if (!(x)) return 100 + __LINE__; } while (0)
#define INVALID_DEST 0x10000003u
#define TOO_LARGE 0x10004004u
#define PAGE 16384u
extern long write(int, const void *, u64);

static u32 trap(long number, u64 a, u64 b, u64 c, u64 d, u64 e) {
    register u64 x0 __asm__("x0") = a, x1 __asm__("x1") = b;
    register u64 x2 __asm__("x2") = c, x3 __asm__("x3") = d;
    register u64 x4 __asm__("x4") = e, x5 __asm__("x5") = 0, x6 __asm__("x6") = 0;
    register long nr __asm__("x16") = number;
    __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) :
        "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
    return x0;
}

static u32 rpc(u32 *msg, u32 capacity) {
    return trap(-31, (u64)msg, 3, msg[1], capacity, msg[3]);
}
#ifdef L04
extern int task_create_identity_token(u32, u32 *);
extern int mach_memory_entry_ownership(u32, u32, u32, u32);
extern int mach_make_memory_entry_64(u32, u64 *, u64, u32, u32 *, u32);
extern int mach_vm_allocate(u32, u64 *, u64, u32);
extern int mach_vm_deallocate(u32, u64, u64);
extern u32 mig_get_reply_port(void);
#endif
static u32 identity(u32 task, u32 reply) {
#ifdef L04
    u32 token = 0;
    if (task_create_identity_token(task,&token) || mig_get_reply_port()!=reply) return 0;
    return token;
#else
    u32 msg[14] = {0x1513,32,task,reply,0,3457,0,1};
    if (rpc(msg,sizeof msg) || msg[0]!=0x80001200 || msg[1]!=48 || msg[3]!=reply ||
        msg[5]!=3557 || msg[6]!=1 || msg[8] || msg[9]!=(17<<16) ||
        msg[10] || msg[11]!=1 || msg[12] || msg[13]!=8) return 0;
    return msg[7];
#endif
}
static u32 entry(u32 task, u32 reply, u64 va, u32 size) {
#ifdef L04
    u64 n = size;
    u32 port = 0;
    if (mach_make_memory_entry_64(task,&n,va,0x500043,&port,0) ||
        n!=size || mig_get_reply_port()!=reply) return 0;
    return port;
#else
    u32 msg[] = {0x80001513,68,task,reply,0,4817,1,0,0,19<<16,0,1,
                 size,0,(u32)va,(u32)(va>>32),0x500043};
    if (rpc(msg,64) || msg[0]!=0x80001200 || msg[1]!=56 || msg[3]!=reply ||
        msg[5]!=4917 || msg[6]!=1 || msg[9]!=(17<<16) || msg[10] || msg[11]!=1 ||
        msg[12]!=size || msg[13] || msg[14] || msg[15]!=8) return 0;
    return msg[7];
#endif
}

static u32 claim(u32 name, u32 reply, u32 owner, u32 tag, u32 flags, u32 cap) {
#ifdef L04
    if (cap==44) return mach_memory_entry_ownership(name,owner,tag,flags);
#endif
    u32 msg[] = {0x80001513,56,name,reply,0,4902,1,owner,0,19<<16,0,1,tag,flags};
    u32 status = rpc(msg,cap);
    if (status) return status;
    if (msg[0]!=0x1200 || msg[1]!=36 || msg[2] || msg[3]!=reply || msg[4] ||
        msg[5]!=5002 || msg[6] || msg[7]!=1 || msg[9] || msg[10]!=8) return ~0u;
    return msg[8];
}

// mach_port_space_info returns a snapshot. Release its OOL mapping each time.
static u32 task_refs(u32 task, u32 reply) {
    u32 msg[27] = {0x1513,24,task,reply,0,3223};
    if (rpc(msg,sizeof msg) || msg[0]!=0x80001200 || msg[1]!=100 ||
        msg[5]!=3323 || msg[6]!=2 || msg[10]!=33*28 || msg[23]!=33 ||
        (task>>8)>=msg[23]) return 0;
    const volatile u32 *row = (const volatile u32 *)(((u64)msg[8]<<32) | msg[7]);
    if (!row) return 0;
    row += (task>>8)*7;
    u32 refs = row[0]==task && row[2]==(1u<<16) ? row[3] : 0;
    u32 release[] = {0x1513,48,task,reply,0,4801,0,1,msg[7],msg[8],msg[10],0};
    if (rpc(release,44) || release[1]!=36 || release[8]) return 0;
    return refs;
}

int main(void) {
    u32 task = trap(-28,0,0,0,0,0);
#ifdef L04
    u32 reply = mig_get_reply_port();
#else
    u32 reply = trap(-26,0,0,0,0,0);
#endif
    CHECK(task && reply);
#ifdef EXTRA_REFS
    CHECK(trap(-28,0,0,0,0,0)==task && trap(-28,0,0,0,0,0)==task);
#endif
    u32 before = task_refs(task,reply);
    CHECK(before);
    for (unsigned round=0; round<2; ++round) {
#ifdef L04
        u64 va = 0;
        int kr = mach_vm_allocate(task,&va,2*PAGE,3);
        if (!round && kr==46 && !va) return 46;
        CHECK(!kr);
#else
        u32 alloc[] = {0x1513,52,task,reply,0,4800,0,1,0,0,2*PAGE,0,3};
        CHECK(!rpc(alloc,52));
        if (!round && alloc[1]==36 && alloc[8]==46) return 46;
        CHECK(alloc[1]==44 && !alloc[8]);
        u64 va = ((u64)alloc[10]<<32) | alloc[9];
#endif
        volatile unsigned char *p = (void *)va;
        CHECK(!p[0] && !p[2*PAGE-1]);
        p[0]=42;
        p[2*PAGE-1]=77;
        u32 part = entry(task,reply,va,PAGE), full = entry(task,reply,va,2*PAGE);
        CHECK(part && full && part!=full);
        CHECK(!entry(task,reply,va+1,PAGE));
        CHECK(!entry(task,reply,va+2*PAGE,PAGE));
        CHECK(claim(part,reply,task,4,0,44)==4);
        CHECK(claim(task,reply,task,4,0,44)==INVALID_DEST);
        CHECK(claim(full,reply,0,4,0,44)==17);
        CHECK(claim(full,reply,part,4,0,44)==17);
        CHECK(claim(full,reply,task,4,0,43)==TOO_LARGE);
        CHECK(claim(full,reply,task,2,0,44)==8);
        CHECK(claim(full,reply,task,4,1,44)==4);
        u32 invalid[] = {0x80001513,56,full,reply,0,4902,1,task,0,17<<16,0,1,4,0};
        CHECK(!rpc(invalid,44) && invalid[8]==(u32)-304);
        u32 badndr[] = {0x80001513,56,full,reply,0,4902,1,task,0,19<<16,0,0,4,0};
        CHECK(!rpc(badndr,44) && badndr[8]==(u32)-304);
        CHECK(!claim(full,reply,task,3,0,44));
        u32 small[14] = {0x1513,32,task,reply,0,3457,0,1};
        CHECK(rpc(small,55)==TOO_LARGE);
        u32 token = identity(task,reply);
        CHECK(token && token!=task && token!=full);
        u32 wrong[14] = {0x1513,32,token,reply,0,3457,0,1};
        CHECK(rpc(wrong,56)==INVALID_DEST);
        CHECK(claim(part,reply,token,4,0,44)==4);
        CHECK(claim(full,reply,token,4,1,44)==4);
        CHECK(!claim(full,reply,token,4,0,44));
        CHECK(!trap(-18,task,token,0,0,0));
        CHECK(claim(full,reply,token,3,0,44)==17);
        CHECK(p[0]==42 && p[2*PAGE-1]==77);
        if (round) break; // Leave a live mapping and rights for exit cleanup.
        CHECK(!trap(-18,task,part,0,0,0));
#ifdef L04
        CHECK(!mach_vm_deallocate(task,va,2*PAGE));
#else
        u32 release[] = {0x1513,48,task,reply,0,4801,0,1,(u32)va,(u32)(va>>32),2*PAGE,0};
        CHECK(!rpc(release,44) && release[1]==36 && !release[8]);
#endif
        CHECK(!claim(full,reply,task,3,0,44));
        CHECK(!trap(-18,task,full,0,0,0));
        CHECK(claim(full,reply,task,4,0,44)==INVALID_DEST);
    }
#ifdef LEAK_COPY
    CHECK(trap(-28,0,0,0,0,0)==task);
#endif
    // Preserve SDK startup rights. Drop only the reference acquired by main.
    if (task_refs(task,reply)!=before) return 91;
    CHECK(!trap(-18,task,task,0,0,0));
    if (before==1) CHECK(trap(-18,task,task,0,0,0)==INVALID_DEST);
    else CHECK(task_refs(task,reply)==before-1);
    CHECK(write(1,"entry passed\n",13)==13);
    return 37;
}
