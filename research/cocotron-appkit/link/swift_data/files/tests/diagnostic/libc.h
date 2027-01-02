// SPDX-License-Identifier: Apache-2.0
// Declaration-only ARM64 object test. Never link this as a provider.
#pragma once
typedef unsigned long size_t;
typedef unsigned long vm_address_t,vm_size_t;
int vm_deallocate(int,vm_address_t,vm_size_t);
int _platform_mach_task_self(void);
#define ERR_SUCCESS 0
int getpagesize(void);
void *memcpy(void *,const void *,size_t);
void *memmove(void *,const void *,size_t);
void *memset(void *,int,size_t);
int memcmp(const void *,const void *,size_t);
void *malloc(size_t);
void *calloc(size_t,size_t);
void *realloc(void *,size_t);
void free(void *);
size_t malloc_good_size(size_t);
int munmap(void *,size_t);
int open(const char *,int,...);
int close(int);
int mkstemp(char *);
long read(int,void *,size_t);
long write(int,const void *,size_t);
int unlink(const char *);
int rename(const char *,const char *);
int *__error(void);
#define errno (*__error())
#define O_RDONLY 0
#define O_WRONLY 1
#define O_CREAT 512
#define O_EXCL 2048
#define O_TRUNC 1024
#define O_CLOEXEC 0x1000000
#define EINTR 4
#define ENOTSUP 45
#define EINVAL 22
#define EIO 5
