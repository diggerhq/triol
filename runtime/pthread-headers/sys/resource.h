// SPDX-License-Identifier: Apache-2.0
#pragma once
struct rlimit { uint64_t rlim_cur, rlim_max; };
int getrlimit(int, struct rlimit *);
