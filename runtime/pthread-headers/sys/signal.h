// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <sys/_types/_sigset_t.h>
#define NSIG 32
#define __DARWIN_NSIG 32
typedef struct { void *ss_sp; size_t ss_size; int ss_flags; } stack_t;
