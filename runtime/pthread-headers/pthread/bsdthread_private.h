// SPDX-License-Identifier: Apache-2.0
#pragma once
struct _pthread_registration_data {
    uint64_t version, dispatch_queue_offset, main_qos;
    uint32_t tsd_offset, return_to_kernel_offset, mach_thread_self_offset;
    uint32_t hint[2], mutex_default_policy, joinable_offset_bits, wq_quantum_expiry_offset;
};
#define PTHREAD_START_CUSTOM 0x01000000
#define PTHREAD_START_QOSCLASS 0x08000000
_Static_assert(sizeof(struct _pthread_registration_data) == 56, "registration size");
_Static_assert(offsetof(struct _pthread_registration_data, tsd_offset) == 24, "registration.tsd_offset");
_Static_assert(offsetof(struct _pthread_registration_data, mach_thread_self_offset) == 32,
               "registration.mach_thread_self_offset");
