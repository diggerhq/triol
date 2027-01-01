/* L01 test harness shared definitions (test configuration only). Apache-2.0. */
#ifndef L01_COMMON_H
#define L01_COMMON_H
#define CTL_PRINT 1        /* x0 = ptr, x1 = len: one "L01 T ..." line */
#define CTL_SPAWN 2        /* x0 = entry, x1 = arg, x2 = tid whose TSD to share or -1 -> tid */
#define CTL_THREAD_EXIT 3  /* ends the calling thread (never the initial one) */
#define CTL_YIELD 4        /* switch to the next runnable thread */
#define CTL_DONE 5         /* x0 = tid -> 1 once that thread has exited */
#define CTL_TICKS 6        /* -> number of timer preemptions so far */
#define CTL_END 7          /* x0 = code: ends the launch */
#define CTL_TPIDRRO 8      /* -> this thread's TPIDRRO_EL0 as the kernel set it */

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
