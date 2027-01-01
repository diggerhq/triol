#pragma once
/* arm64 Darwin opaque storage includes an eight-byte signature. */
typedef struct { long __sig; char __opaque[56]; } __darwin_pthread_mutex_t;
typedef struct { long __sig; char __opaque[40]; } __darwin_pthread_cond_t;
typedef struct _opaque_pthread_t *__darwin_pthread_t;
typedef unsigned long __darwin_pthread_key_t;
typedef struct { long __sig; char __opaque[8]; } __darwin_pthread_once_t;
