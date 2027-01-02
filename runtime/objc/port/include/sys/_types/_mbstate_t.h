/* Tirol R01 (original): Darwin mbstate_t (128-byte union). */
#ifndef _TIROL_MBSTATE_T
#define _TIROL_MBSTATE_T
typedef union { char __mbstate8[128]; long long _mbstateL; } __mbstate_t;
typedef __mbstate_t mbstate_t;
#endif
