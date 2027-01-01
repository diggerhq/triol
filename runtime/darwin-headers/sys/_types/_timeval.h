#pragma once
#include <sys/_types/_time_t.h>
#include <sys/_types/_suseconds_t.h>
struct timeval { time_t tv_sec; suseconds_t tv_usec; };
