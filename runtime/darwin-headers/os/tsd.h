#pragma once
/* Darwin LP64 direct thread slots. Pointer munging uses per-thread slot 7. */
#define __TSD_THREAD_SELF 0
#define __TSD_ERRNO 1
#define __TSD_MACH_THREAD_SELF 3
#define __TSD_PTR_MUNGE 7
#ifdef __ASSEMBLER__
#define _OS_PTR_MUNGE_TOKEN(base,dst) mrs base, TPIDRRO_EL0 %% and base, base, #-8 %% ldr dst, [base, #56]
#define _OS_PTR_MUNGE(dst,src,key) eor dst, src, key
#define _OS_PTR_UNMUNGE(dst,src,key) eor dst, src, key
#endif
