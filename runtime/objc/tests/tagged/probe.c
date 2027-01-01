/* R01 tagged-pointer probe (original, Apache-2.0). Runs objc4-951.7's own
   inline tagged-pointer encoder and decoder (objc/objc-internal.h, arm64
   macOS layout) against the tag permutation table and obfuscator read out of
   the built libobjc.A.dylib, and prints one line per probe:
     <name> <tag> <payload> <pointer> <decoded tag> <decoded payload>
   Built for aarch64-linux and run under qemu-aarch64 (user mode): the
   encoder is pure arithmetic, so no Tirol guest is needed for this check. */
#include <objc/objc-internal.h>

uint8_t objc_debug_tag60_permutations[8];
uintptr_t objc_debug_taggedpointer_obfuscator;

static long sys_write(const char *p, unsigned long n) {
    register long x0 __asm__("x0") = 1;
    register const char *x1 __asm__("x1") = p;
    register unsigned long x2 __asm__("x2") = n;
    register long x8 __asm__("x8") = 64;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x1), "r"(x2), "r"(x8) : "memory");
    return x0;
}
static void sys_exit(int c) {
    register long x0 __asm__("x0") = c;
    register long x8 __asm__("x8") = 93;
    __asm__ volatile("svc #0" : : "r"(x0), "r"(x8));
    __builtin_unreachable();
}
static char buf[4096];
static unsigned long pos;
static void puts_(const char *s) { while (*s) buf[pos++] = *s++; }
static void hex(uint64_t v) {
    puts_("0x");
    for (int i = 60; i >= 0; i -= 4) buf[pos++] = "0123456789abcdef"[(v >> i) & 15];
}
static uint64_t parse(const char *s) {
    uint64_t v = 0;
    if (s[0] == '0' && s[1] == 'x') s += 2;
    for (; *s; s++) v = v * 16 + (uint64_t)(*s <= '9' ? *s - '0' : (*s | 32) - 'a' + 10);
    return v;
}

static void probe(const char *name, objc_tag_index_t tag, uintptr_t payload) {
    void *p = _objc_makeTaggedPointer(tag, payload);
    puts_(name); puts_(" "); hex((uint64_t)tag); puts_(" "); hex(payload); puts_(" ");
    hex((uint64_t)(uintptr_t)p); puts_(" ");
    hex((uint64_t)_objc_getTaggedPointerTag(p)); puts_(" ");
    hex((uint64_t)_objc_getTaggedPointerValue(p)); puts_("\n");
}

/* argv[1] = the 8-byte permutation table as 16 hex digits (byte 0 first),
   argv[2] = the obfuscator word. */
int main(int argc, char **argv) {
    if (argc != 3) sys_exit(2);
    uint64_t t = parse(argv[1]);
    for (int i = 0; i < 8; i++) objc_debug_tag60_permutations[i] = (uint8_t)(t >> (56 - 8 * i));
    objc_debug_taggedpointer_obfuscator = (uintptr_t)parse(argv[2]);
    /* NSString payload: up to 7 ASCII bytes, then the length in the low 4 bits
       (Foundation's encoding, an interface fact); NSNumber: value << 8 | type
       (3 = 64-bit integer). */
    probe("nsstring_a", OBJC_TAG_NSString, (0x61u << 4) | 1);
    probe("nsstring_abc", OBJC_TAG_NSString, (0x636261ull << 4) | 3);
    probe("nsnumber_42", OBJC_TAG_NSNumber, (42u << 8) | 3);
    probe("nsnumber_m1", OBJC_TAG_NSNumber, ((uintptr_t)-1 << 8 | 3) & ((1ull << 60) - 1));
    probe("nsindexpath_7", OBJC_TAG_NSIndexPath, 7);
    probe("nsdate_1", OBJC_TAG_NSDate, 1);
    sys_write(buf, pos);
    return 0;
}

/* Freestanding entry: x0 = argc, argv on the stack per the Linux ABI. */
__asm__(".globl _start\n_start:\n  ldr x0, [sp]\n  add x1, sp, #8\n  bl main\n  mov x8, #93\n  svc #0\n");
