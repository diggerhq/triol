#pragma once
#include <sys/_types/_time_t.h>
struct timespec { time_t tv_sec; long tv_nsec; };
