#include "probe.h"

int main(void) {
    struct termios saved, raw;
    if (tcgetattr(0, &saved) || tcgetattr(0, &raw)) return 10;
    cfmakeraw(&raw);
    if (tcsetattr(0, TCSAFLUSH, &raw)) return 11;

    const char *keys = "a\003\032\034\033[A\r";
    int ok = say("raw\n");
    char buf[16];
    while (ok && *keys)
        ok = read(0, buf, 1) == 1 && buf[0] == *keys++;
    if (tcsetattr(0, TCSAFLUSH, &saved)) return 12;
    if (!ok || !say("cooked\n")) return 13;
    if (read(0, buf, sizeof buf) != 4 || buf[0] != 'h' ||
        buf[1] != 'i' || buf[2] != 'x' || buf[3] != '\n') return 14;
    return say("raw ok\n") ? 0 : 15;
}
