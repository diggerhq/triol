#ifndef TIROL_LAUNCHER_H
#define TIROL_LAUNCHER_H

// Private C05 stream, native arm64 words. Physical coordinates from top left.
struct tirol_launcher {
    unsigned orientation, pinning, auto_hide, visible;
    unsigned x, y, width, height, tile, generation, screen_width, screen_height;
};
_Static_assert(sizeof(struct tirol_launcher) == 48, "launcher reply");
enum { TIROL_QUERY, TIROL_AUTO_HIDE, TIROL_MOTION, TIROL_HIT };

static inline long tirol_call(long nr, long a, long b, long c) {
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    register long x16 __asm__("x16") = nr;
    __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs"
        : "+r"(x0), "+r"(x1) : "r"(x2), "r"(x16) : "memory", "cc");
    return x0;
}

static inline long tirol_connect_launcher(void) {
    static const struct { unsigned char len, family; char path[104]; }
        addr = {sizeof(addr), 1, "/tmp/tirol-launcher"};
    long fd = tirol_call(97, 1, 1, 0);
    if (fd < 0) return fd;
    long rc = tirol_call(98, fd, (long)&addr, sizeof(addr));
    if (!rc) return fd;
    tirol_call(6, fd, 0, 0);
    return rc;
}

static inline long tirol_launcher_request(struct tirol_launcher *reply,
                                         unsigned op, unsigned a, unsigned b) {
    const unsigned command[] = {op, a, b};
    struct { unsigned error; struct tirol_launcher value; } response;
    long fd = tirol_connect_launcher();
    if (fd < 0) return fd;
    long n = tirol_call(4, fd, (long)command, sizeof(command));
    if (n == sizeof(command)) n = tirol_call(3, fd, (long)&response, sizeof(response));
    tirol_call(6, fd, 0, 0);
    if (n != sizeof(response)) return n < 0 ? n : -5;
    if (response.error) return -(long)response.error;
    *reply = response.value;
    return 0;
}

// X01 scale 2. CGS coordinates start at the top, AppKit at the bottom.
struct tirol_points { unsigned x, y, w, h; };
static inline struct tirol_points tirol_work_area(_Bool bottom_left) {
    struct tirol_launcher s;
    if (tirol_launcher_request(&s, TIROL_QUERY, 0, 0) ||
        s.screen_width != 800 || s.screen_height != 600 ||
        s.width > 800 || s.height > 600 || s.x > 800 - s.width ||
        s.y > 600 - s.height || ((s.x | s.y | s.width | s.height) & 1))
        __builtin_trap();
    unsigned y = bottom_left ? 600 - s.y - s.height : s.y;
    return (struct tirol_points){s.x / 2, y / 2, s.width / 2, s.height / 2};
}
#endif
