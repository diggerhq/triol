#pragma once
#ifndef __ASSEMBLER__
#include <sys/types.h>
#endif
#define BSD 199506
#define NBBY 8
#define MAXPATHLEN 1024
#define MAXNAMLEN 255
#define MAXHOSTNAMELEN 256
#define MAXSYMLINKS 32
#define DEV_BSIZE 512
#define MAXBSIZE 1048576
#define howmany(x,y) (((x)+(y)-1)/(y))
#define roundup(x,y) (howmany(x,y)*(y))
#define powerof2(x) ((((x)-1)&(x)) == 0)
#define MIN(x,y) ((x)<(y)?(x):(y))
#define MAX(x,y) ((x)>(y)?(x):(y))
