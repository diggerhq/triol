/* Original probe: terminate by a signal after writing one line to each stream. */
#include <signal.h>
#include "common.h"

int main(void) {
    out(1, "before signal\n");
    out(2, "raising SIGTERM\n");
    kill(getpid(), SIGTERM);
    out(1, "not reached\n");
    return 0;
}
