"""Compile only the public C01 division path, with freestanding declarations."""
from pathlib import Path

src = Path("../../fixtures/native/src/probe.c").read_text()
print("""
typedef struct opaque FILE;
extern FILE *__stdoutp, *__stderrp;
#define stdout __stdoutp
#define stderr __stderrp
extern int fputs(const char *, FILE *), putchar(int);
extern unsigned long initial_guard(void), __stack_chk_guard;
""")
print(src[src.index("static int usage("):src.index("static int mode_echo(")])
print(src[src.index("static int mode_divide("):src.index("int main(")])
print("""
int main(int argc, char **argv) {
    if (!initial_guard() || initial_guard() != __stack_chk_guard) return 120;
    return mode_divide(argc, argv);
}
""")
