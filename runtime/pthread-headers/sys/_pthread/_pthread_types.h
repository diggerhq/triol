// SPDX-License-Identifier: Apache-2.0
#pragma once
typedef struct pthread_s *pthread_t;
typedef unsigned long pthread_key_t;
typedef struct {
    long sig;
    struct { struct { unsigned ulock:1; } options; } mtxopts;
    char reserved[52];
} pthread_mutex_t;
#define TIROL_STORAGE(name, size) typedef struct { long sig; char reserved[size-8]; } name
TIROL_STORAGE(pthread_attr_t, 64);
TIROL_STORAGE(pthread_mutexattr_t, 16);
TIROL_STORAGE(pthread_cond_t, 48);
TIROL_STORAGE(pthread_condattr_t, 16);
TIROL_STORAGE(pthread_rwlock_t, 200);
TIROL_STORAGE(pthread_rwlockattr_t, 16);
TIROL_STORAGE(pthread_once_t, 16);
#undef TIROL_STORAGE
