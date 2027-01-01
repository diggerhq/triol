// Dependency initializer before protected main.
extern unsigned long __stack_chk_guard;
static unsigned long first;
__attribute__((constructor)) static void capture(void) { first = __stack_chk_guard; }
unsigned long initial_guard(void) { return first; }
