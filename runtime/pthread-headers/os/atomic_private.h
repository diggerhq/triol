// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdatomic.h>
#define os_atomic_load(p,order) __atomic_load_n(p,memory_order_##order)
#define os_atomic_xchg(p,v,order) __atomic_exchange_n(p,v,memory_order_##order)
#define os_atomic_cmpxchg(p,old,v,order) __extension__ ({ \
    __typeof__(*(p)) expected_ = (old); \
    __atomic_compare_exchange_n(p,&expected_,v,0,memory_order_##order,__ATOMIC_RELAXED); \
})
#define os_atomic_or(p,v,order) __atomic_or_fetch(p,v,memory_order_##order)
#define os_atomic_rmw_loop(p,old,v,order,body) do { \
    (old) = os_atomic_load(p,relaxed); \
    do body while (!__atomic_compare_exchange_n(p,&(old),v,0,memory_order_##order,__ATOMIC_RELAXED)); \
} while (0)
