// Stub Tirol menu-bar server (stands in for X03 + a future menu protocol).
// Reads a replay script on stdin, prints MB0 snapshots and the action trace.
//   KEY <mods-hex> <chars>   key down, delivered through NSApp sendEvent:
//   ACT <path>               the shell picks a menu-bar item
//   CTX <x> <y>              right click in the key window's content view
//   PICK <path>|-            answer to the next contextual menu
#import "../Menus.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void AppLaunch(void);
static char line[256];

void Trace(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vprintf(fmt, ap);
    va_end(ap);
    putchar('\n');
}
void U06BarPublish(const char *lines, unsigned long len) { fwrite(lines, 1, len, stdout); }
static BOOL Next(void) {
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\r\n")] = 0;
        char *h = strchr(line, '#');
        if (h) *h = 0;
        for (size_t n = strlen(line); n && line[n - 1] == ' '; n--) line[n - 1] = 0;
        if (*line) { printf("I %s\n", line); return YES; }
    }
    return NO;
}
BOOL U06BarPopUp(const char *lines, unsigned long len, NSPoint where, char *path, unsigned long cap) {
    printf("B popup %g %g\n", where.x, where.y);
    fwrite(lines, 1, len, stdout);
    if (!Next() || strncmp(line, "PICK ", 5)) { printf("T0 PANIC popup_without_pick\n"); exit(2); }
    if (!strcmp(line + 5, "-") || strlen(line + 5) >= cap) return NO;
    strcpy(path, line + 5);
    return YES;
}
_Noreturn void U06Unsupported(const char *what) {
    printf("T0 UNSUPPORTED 0 %s\n", what);
    fflush(stdout);
    exit(77);
}

int main(void) {
    AppLaunch();
    while ([NSApp isRunning] && Next()) {
        char a[64], b[64];
        if (sscanf(line, "KEY %63s %63s", a, b) == 2) {
            NSString *c = [NSString stringWithUTF8String:b];
            NSEvent *e = [NSEvent keyWithFlags:strtoul(a, 0, 16) characters:c];
            [NSApp sendEvent:e];
            [e release];
            [c release];
        } else if (sscanf(line, "ACT %63s", a) == 1) {
            printf("B act %d\n", U06MenuBarPerform(a));
            U06MenusNeedUpdate();
        } else if (sscanf(line, "CTX %63s %63s", a, b) == 2) {
            NSPoint p = {atof(a), atof(b)};
            NSEvent *e = [NSEvent rightMouseAt:p window:[NSApp keyWindow]];
            [NSApp sendEvent:e];
            [e release];
        } else {
            printf("T0 PANIC bad_script_line\n");
            return 2;
        }
    }
    printf("END\n");
    return 0;
}
