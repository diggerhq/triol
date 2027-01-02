/* A separate local target in each image detects missing or misapplied slides. */
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
static int target;
static int *volatile slots[51200] = {[0 ... 51199] = &target};

__attribute__((constructor)) static void check_slots(void) {
    if (pid() <= 0) __builtin_trap();
    for (unsigned i = 0; i < sizeof slots / sizeof slots[0]; ++i)
        if (slots[i] != &target) __builtin_trap();
}
