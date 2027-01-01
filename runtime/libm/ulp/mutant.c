// SPDX-License-Identifier: Apache-2.0
// Test only. L12's sin_up_sparse build hook renames the original sin.
#include <stdint.h>

double __l12_inner_sin(double);
double sin(double x) {
    union { double value; uint64_t bits; } result = {__l12_inner_sin(x)};
    // sin is positive and normal here. Four representable steps upward.
    if (x >= 0.5 && x < 0.75)
        result.bits += 4;
    return result.value;
}
