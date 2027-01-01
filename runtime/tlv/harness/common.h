/* L01 test harness shared definitions (test configuration only). Apache-2.0. */
#ifndef L01_COMMON_H
#define L01_COMMON_H
/* ctl() ops, implemented at EL0 by el0.c on Darwin calls (K01 for threads). */
#define CTL_PRINT 1   /* x0 = ptr, x1 = len: one "L01 T ..." line (write(1, ...)) */
#define CTL_SPAWN 2   /* x0 = entry, x1 = arg, x2 = thread whose pthread_t to share or -1
                       * -> thread number (bsdthread_create) */
#define CTL_YIELD 4   /* swtch_pri */
#define CTL_JOIN 5    /* x0 = thread number: wait until its entry returned (ulock_wait) */
#define CTL_TICKS 6   /* -> timer preemptions so far in this launch (svc #0x7e, harness) */
#define CTL_END 7     /* x0 = code: exit(code) */
#define CTL_STARTS 8  /* -> threads started; x0 = u64 * that gets the count of bad starts */
#define CTL_SYSCALL 9 /* x0 = BSD call number, x1, x2 = its first two arguments */

#define JQ_BLOB_ADDR 0x48000000ul /* QEMU loader puts ttlv's TLVB blob for jq here */
#define MAX_THREADS 8
#define TSD_SLOTS 256
#ifndef __ASSEMBLER__
typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef unsigned char u8;
#endif
#endif
