// SPDX-License-Identifier: Apache-2.0
#include <unistd.h>
extern int checkGeometry(double);
#ifdef OVERLAY
extern int pixels(void);
#endif
int main(void) {
    int result = checkGeometry(4.25);
#ifdef OVERLAY
    if (!result) result = pixels();
#endif
    if (!result) write(2, "CGFloat passed\n", 15);
    return result;
}
