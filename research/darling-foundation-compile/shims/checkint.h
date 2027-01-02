#define CHECKINT_NO_ERROR 0
#define check_uint64_add(a, b, err) ({ uint64_t _sum; if (__builtin_add_overflow((a), (b), &_sum)) *(err) = 1; _sum; })
