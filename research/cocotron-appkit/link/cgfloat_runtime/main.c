// SPDX-License-Identifier: Apache-2.0
#include <unistd.h>
extern int checkGeometry(double);
int main(void) {
    int result = checkGeometry(4.25);
    if (!result) write(2, "CGFloat passed\n", 15);
    return result;
}
