// The no-grants policy treats options as opaque, never as authority.
extern unsigned char AXIsProcessTrusted(void);
extern unsigned char AXIsProcessTrustedWithOptions(const void *);
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
int main(void) {
    if (pid() <= 0) return 40;
    unsigned request = 1;
    if (AXIsProcessTrusted()) return 41;
    if (AXIsProcessTrustedWithOptions(0)) return 42;
    if (AXIsProcessTrustedWithOptions(&request)) return 43;
    return request == 1 && !AXIsProcessTrusted() ? 37 : 44;
}
