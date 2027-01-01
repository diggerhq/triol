// Invoke #425's exact probe in a fresh C05 process. Preserve both C06 imports.
#define main job_main
#include <probe.c>
#undef main
extern long c06_pid_seen(void);
static long (*volatile seen)(void) = c06_pid_seen;
int main(void) {
    if (seen() != getpid()) return 71;
    char key[] = {KEY,0};
    char *args[] = {"/bin/probe", key, 0};
    if ((KEY=='d' || KEY=='e' || KEY=='f') && probe('a')) return 72;
    int result = job_main(2,args);
    if (KEY=='u' || KEY=='w') return result==-2 ? 0 : 73;
    return result;
}
