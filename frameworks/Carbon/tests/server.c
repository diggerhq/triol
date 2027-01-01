/* Test-only stub of the desktop input server (ports.h server side).
 * Stands in for X04 (keyboard records in X04's NSEvent line grammar,
 * desktop/input/src/encode.rs on worker/X04) and U01 (focus, delivery to
 * the key window). Two simulated processes: 1 = the test app (Carbon in
 * this binary), 2 = "editor", which owns the focused window. */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../src/ports.h"
#include "server.h"

#define MAX_HK 32
static struct { uint32_t code, mods; uint64_t token; int pid, used; } hk[MAX_HK];
static struct { uint64_t token; int pid, down; } held[128];
static int layout;
const char *server_focus = "editor";

static int claim(uint32_t code, uint32_t mods, uint64_t token, int pid)
{
    int free_slot = -1;
    for (int i = 0; i < MAX_HK; i++) {
        if (hk[i].used && hk[i].code == code && hk[i].mods == mods) return TIROL_HK_EXISTS;
        if (!hk[i].used && free_slot < 0) free_slot = i;
    }
    if (free_slot < 0) return TIROL_HK_FULL;
    hk[free_slot].code = code;
    hk[free_slot].mods = mods;
    hk[free_slot].token = token;
    hk[free_slot].pid = pid;
    hk[free_slot].used = 1;
    return TIROL_HK_OK;
}

int tirol_hotkey_server_register(uint32_t code, uint32_t mods, uint64_t token) { return claim(code, mods, token, 1); }
int server_register_other(uint32_t code, uint32_t mods) { return claim(code, mods, 1000, 2); }

void tirol_hotkey_server_unregister(uint64_t token)
{
    for (int i = 0; i < MAX_HK; i++)
        if (hk[i].used && hk[i].pid == 1 && hk[i].token == token) hk[i].used = 0;
}

int tirol_input_layout_current(void) { return layout; }
int tirol_input_layout_select(int l)
{
    if (l < 0 || l > 2) return -1;
    layout = l;
    return 0;
}

void tirol_unsupported(const char *what)
{
    size_t n = strlen(what);
    if (n < 1 || n > 32 || strspn(what, "0123456789abcdefghijklmnopqrstuvwxyz_") != n) {
        printf("T0 PANIC bad unsupported name\n");
        exit(70);
    }
    printf("T0 UNSUPPORTED 1 %s\n", what);
}

/* An ordinary key goes to the focused window's process. */
static void deliver(const char *what, unsigned code, uint64_t flags)
{
    printf("%s %s k=%02x f=%" PRIx64 "\n", server_focus, what, code, flags);
}

/* One X04 keyboard record: t=10|11 k=<hex> f=<hex> ... or t=12 k= f=. */
int server_inject(const char *line)
{
    unsigned t, code;
    uint64_t flags;
    if (sscanf(line, "t=%u k=%x f=%" SCNx64, &t, &code, &flags) != 3 || code > 0x7f) return -1;
    if (t == 12) {
        tirol_carbon_modifier_flags(flags);
        return 0;
    }
    if (t != 10 && t != 11) return -1;
    tirol_carbon_modifier_flags(flags);
    if (t == 10) {
        uint32_t mods = tirol_carbon_hotkey_mods(flags);
        for (int i = 0; i < MAX_HK; i++)
            if (hk[i].used && hk[i].code == code && hk[i].mods == mods) {
                held[code].token = hk[i].token;
                held[code].pid = hk[i].pid;
                held[code].down = 1;
                if (hk[i].pid == 1)
                    tirol_carbon_hotkey_event(hk[i].token, 1);
                else
                    printf("pid2 hotkey pressed k=%02x\n", code);
                return 0;
            }
        deliver("keyDown", code, flags);
        return 0;
    }
    if (held[code].down) { /* release goes to whoever got the press */
        held[code].down = 0;
        if (held[code].pid == 1)
            tirol_carbon_hotkey_event(held[code].token, 0);
        else
            printf("pid2 hotkey released k=%02x\n", code);
        return 0;
    }
    deliver("keyUp", code, flags);
    return 0;
}
