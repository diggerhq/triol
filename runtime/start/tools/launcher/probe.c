typedef unsigned long word;
extern int draw(void);
static volatile int marker = 17;
static long call(long nr, word a, word b, word c) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register word x3 __asm__("x3") = 0;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x16) : "cc", "memory");
  if (nr == 2 && x0 > 0 && x1) return 0;
  return x0;
}

#include "launcher.h"
extern void CoreDockGetOrientationAndPinning(int *, int *);
extern _Bool CoreDockGetAutoHideEnabled(void);
extern void CoreDockSetAutoHideEnabled(_Bool);

static int check(unsigned hidden, unsigned visible, unsigned generation) {
    int o = -1, p = -1;
    CoreDockGetOrientationAndPinning(&o, &p);
    struct tirol_launcher s;
    if (o != 3 || p != 1 || CoreDockGetAutoHideEnabled() != hidden ||
        tirol_launcher_request(&s, TIROL_HIT, 20, 60)) return 0;
    struct tirol_points cg = tirol_work_area(0), ns = tirol_work_area(1);
    if (cg.x != (hidden ? 0 : 32) || cg.y != 14 || cg.h != 286 ||
        cg.w != (hidden ? 400 : 368) || ns.y || ns.x != cg.x ||
        ns.w != cg.w || ns.h != cg.h) return 0;
    return s.width == (hidden ? 800 : 736) && s.height == 572 &&
        s.x == (hidden ? 0 : 64) && s.y == 28 && s.visible == visible &&
        s.tile == visible && s.generation == generation &&
        s.screen_width == 800 && s.screen_height == 600;
}

#ifdef LIVE
static int snapshot(void) {
    char byte;
    if (call(4, 1, (word)"FRAME\n", 6) != 6) return 0;
    long n;
    do { n = call(3, 0, (word)&byte, 1); } while (n == -35);
    return n == 1 && byte == 'c';
}
#endif

int main(void) {
    int rc = draw();
    if (rc != 37) return rc;
    struct tirol_launcher s;
    long init = tirol_launcher_request(&s, TIROL_QUERY, 0, 0);
    if (init == -2 || init == -61) return 78;
    if (init == -6) return 79;
    if (init || !s.generation) return 80;
    unsigned g = s.generation;
    // One slow request must not monopolize the display. Split an update
    // around a second connection, then close it without completing the write.
    long partial = tirol_connect_launcher();
    unsigned command[] = {TIROL_AUTO_HIDE,1,0};
    if (partial < 0 || call(4,partial,(word)command,8) != 8 ||
        !check(0,1,g) || call(6,partial,0,0)) return 97;
    long split = tirol_connect_launcher();
    command[1] = 0;
    unsigned response[13];
    if (split < 0 || call(4,split,(word)command,4) != 4 ||
        call(4,split,(word)(command+1),8) != 8 ||
        call(3,split,(word)response,52) != 52 || response[0] ||
        response[10] != g || call(6,split,0,0)) return 98;
    if (tirol_launcher_request(&s, TIROL_AUTO_HIDE, 2, 0) != -22 ||
        tirol_launcher_request(&s, TIROL_MOTION, 800, 0) != -22 ||
        !check(0, 1, g)) return 81;
#ifdef LIVE
    if (!snapshot()) return 82;
#endif
    CoreDockSetAutoHideEnabled(1);
    if (!check(1, 0, ++g)) return 83;
#ifdef LIVE
    if (!snapshot()) return 84;
#else
    long parent = call(20, 0, 0, 0);
    long child = call(2, 0, 0, 0);
    if (child < 0) return 85;
    if (child) {
        int status = 0;
        if (child <= parent || call(7, child, (word)&status, 0) != child) return 86;
        if (status != (23 << 8)) return 87;
        return marker == 17 && check(0, 1, g+3) ? 37 : 88;
    }
    marker = 99;
    if (call(20, 0, 0, 0) <= parent || call(6,3,0,0) || !check(1,0,g)) return 89;
#endif
    if (tirol_launcher_request(&s, TIROL_MOTION, 0, 60)) return 90;
    CoreDockSetAutoHideEnabled(1);
    if (!check(1, 1, ++g)) return 91;
#ifdef LIVE
    if (!snapshot()) return 92;
#endif
    if (tirol_launcher_request(&s, TIROL_MOTION, 64, 60) || !check(1, 0, ++g)) return 93;
#ifdef LIVE
    if (!snapshot()) return 94;
#endif
    CoreDockSetAutoHideEnabled(0);
    if (!check(0, 1, ++g)) return 95;
#ifdef LIVE
    return snapshot() ? 37 : 96;
#else
    return 23;
#endif
}
