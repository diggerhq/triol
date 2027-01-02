// SPDX-License-Identifier: Apache-2.0
#include <stdio.h>
#include <stdlib.h>

extern char *tirol_strerror(int);

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    return fputs(tirol_strerror(atoi(argv[1])), stdout) < 0;
}
