#pragma once
#include <sys/cdefs.h>
#include <sys/_pthread/_pthread_types.h>
typedef __darwin_pthread_t pthread_t;
typedef __darwin_pthread_key_t pthread_key_t;
typedef __darwin_pthread_mutex_t pthread_mutex_t;
typedef __darwin_pthread_cond_t pthread_cond_t;
typedef __darwin_pthread_once_t pthread_once_t;
#define PTHREAD_MUTEX_INITIALIZER {0x32aaaba7L,{0}}
#define PTHREAD_ONCE_INIT {0x30b1bcbaL,{0}}
__BEGIN_DECLS
pthread_t pthread_self(void);
int pthread_main_np(void);
int pthread_once(pthread_once_t *, void (*)(void));
void *pthread_getspecific(pthread_key_t);
int pthread_setspecific(pthread_key_t, const void *);
int pthread_key_create(pthread_key_t *, void (*)(void *));
int pthread_key_delete(pthread_key_t);
int pthread_mutex_lock(pthread_mutex_t *);
int pthread_mutex_unlock(pthread_mutex_t *);
int pthread_mutex_trylock(pthread_mutex_t *);
int pthread_mutex_destroy(pthread_mutex_t *);
void pthread_testcancel(void);
__END_DECLS
