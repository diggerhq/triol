/* Original negative-control probe: never exits, so the runner's timeout must fire. */
#include "common.h"

int main(void) {
    out(1, "hanging\n");
    for (;;) pause();
}
