/* Tirol R01 (original): libunwind unw_* API subset (arm64 layout: context 66
   words, cursor 127 words, as in the macOS libunwind ABI). */
#ifndef _TIROL_LIBUNWIND_H
#define _TIROL_LIBUNWIND_H
#include <stdint.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
typedef uint64_t unw_word_t;
typedef int unw_regnum_t;
typedef struct unw_context_t { uint64_t data[66]; } unw_context_t;
typedef struct unw_cursor_t { uint64_t data[127]; } unw_cursor_t;
typedef struct unw_proc_info_t {
    unw_word_t start_ip, end_ip, lsda, handler, gp, flags;
    uint32_t format, unwind_info_size;
    unw_word_t unwind_info, extra;
} unw_proc_info_t;
enum { UNW_ESUCCESS = 0 };
enum { UNW_REG_IP = -1, UNW_REG_SP = -2 };
int unw_getcontext(unw_context_t *);
int unw_init_local(unw_cursor_t *, unw_context_t *);
int unw_step(unw_cursor_t *);
int unw_get_reg(unw_cursor_t *, unw_regnum_t, unw_word_t *);
int unw_get_proc_info(unw_cursor_t *, unw_proc_info_t *);
__END_DECLS
#endif
