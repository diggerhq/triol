// Original C06-2 arm64 Mach-O probe, Apache-2.0. Keep the C06 challenge checks.
#define main challenge
#include "../fixtures/c06prog.c"
#undef main

typedef unsigned long word;
static long call(word n, word a, word b, word c, word d, word e, int *second) {
    register word x0 asm("x0") = a, x1 asm("x1") = b, x2 asm("x2") = c;
    register word x3 asm("x3") = d, x4 asm("x4") = e, x16 asm("x16") = n;
    asm volatile("svc #0x80\n cneg x0,x0,cs"
                 : "+r"(x0), "+r"(x1)
                 : "r"(x2), "r"(x3), "r"(x4), "r"(x16) : "cc","memory");
    if (second) *second = (int)x1;
    return (long)x0;
}
#define SYS(n,a,b,c) call(n,(word)(a),(word)(b),(word)(c),0,0,0)
#define CHECK(row,test) do { if (!(test)) return row; } while (0)

static volatile int caught;
static void trampoline(word handler, word style, word sig, word info, word ctx, word token) {
    caught = sig;
    SYS(184,ctx,style,token);
    __builtin_trap();
}

int main(int argc, char **argv) {
    int pid = p_getpid(), pg = 0, status = 0, w = -1;
    const char *args[] = {"/absent", 0};
    unsigned mask = 1u << 29, old = 0;
    word action[] = {(word)trampoline, (word)trampoline, 0};
    CHECK(41, SYS(7,-1,&status,1) == -10);
    CHECK(42, SYS(147,0,0,0) == pid);
    CHECK(43, SYS(82,0,0,0) == -1);
    CHECK(44, SYS(81,0,0,0) == pid);
    CHECK(45, SYS(54,0,0x80047476,&pid) == 0);
    CHECK(46, SYS(54,0,0x40047477,&pg) == 0 && pg == pid);
    long r = call(42,0,0,0,0,0,&w);
    CHECK(47, r >= 3 && w >= 3 && r != w);
    CHECK(48, SYS(90,w,9,0) == 9);
    CHECK(49, SYS(92,9,2,1) == 0 && SYS(92,9,1,0) == 1 && SYS(92,w,1,0) == 0);
    CHECK(50, SYS(4,9,"X",1) == 1 && SYS(3,r,&status,1) == 1 && status == 'X');
    CHECK(51, SYS(6,r,0,0)==0 && SYS(6,w,0,0)==0 && SYS(6,9,0,0)==0);
    CHECK(52, SYS(46,30,action,0)==0);
    CHECK(53, SYS(48,3,&mask,&old)==0 && old==0);
    CHECK(54, SYS(37,pid,30,0)==0 && !caught);
    CHECK(55, SYS(111,0,0,0)==-4 && caught==30);
    CHECK(56, SYS(48,3,0,&old)==0 && old==mask);
    CHECK(57, call(244,(word)&status,(word)args[0],0,(word)args,0,0)==-2);
    CHECK(58, SYS(59,args[0],args,0)==-2);
    CHECK(59, SYS(7,-1,1,1)==-14);
    CHECK(60, SYS(90,9,8,0)==-9);
#ifdef UNKNOWN
    SYS(999,0,0,0);
#elif defined(ADESC)
    word desc[16] = {0};
    SYS(244,&status,args[0],desc);
#endif
    return challenge(argc,argv);
}
