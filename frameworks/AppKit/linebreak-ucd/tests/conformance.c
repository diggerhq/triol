// SPDX-License-Identifier: Apache-2.0
// Runs every test line of UCD LineBreakTest.txt through lb_breaks32 and
// lb_breaks16 and compares each position (x = LB_NO, / = LB_ALLOWED or
// LB_MANDATORY). Prints one FAIL line per failing test line:
//   FAIL line <n>: pos <k> expected <x|/> got <x|/> | <original line>
// then "RESULT PASS <n>/<n>" or "RESULT FAIL <bad>/<n>". Exit 0 only on PASS.
//
//   conformance <LineBreakTest.txt> [--disable RULE] [--override CP=CLASS]
// --disable and --override need a -DLB_MUTANTS build (negative controls).
#include "lb.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXCP 4096
#define MAXLINE (1 << 17)

#ifdef LB_MUTANTS
static const char *names[LB_COUNT] = {
    "BK", "CR", "LF", "NL", "SP", "ZW", "ZWJ", "CM", "WJ", "GL", "BA", "HY", "BB", "B2",
    "CB", "CL", "CP", "EX", "IS", "SY", "OP", "QU", "NS", "IN", "NU", "PR", "PO", "AL",
    "HL", "ID", "EB", "EM", "RI", "JL", "JV", "JT", "H2", "H3", "AK", "AP", "AS", "VI", "VF"};
#endif

static int utf16(const uint32_t *cp, size_t n, uint16_t *u, size_t *map) {
    size_t k = 0;
    for (size_t i = 0; i < n; i++) {
        map[i] = k;
        if (cp[i] >= 0x10000) {
            u[k++] = (uint16_t)(0xD800 + ((cp[i] - 0x10000) >> 10));
            u[k++] = (uint16_t)(0xDC00 + ((cp[i] - 0x10000) & 0x3FF));
        } else {
            u[k++] = (uint16_t)cp[i];
        }
    }
    map[n] = k;
    return (int)k;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s LineBreakTest.txt [--disable RULE] [--override CP=CLASS]\n", argv[0]);
        return 2;
    }
    for (int i = 2; i < argc; i++) {
#ifdef LB_MUTANTS
        if (!strcmp(argv[i], "--disable") && i + 1 < argc) {
            lb_disabled_rule = argv[++i];
            continue;
        }
        if (!strcmp(argv[i], "--override") && i + 1 < argc) {
            char *eq = strchr(argv[++i], '=');
            int cls = -1;
            for (int c = 0; eq && c < LB_COUNT; c++)
                if (!strcmp(eq + 1, names[c])) cls = c;
            if (cls < 0) { fprintf(stderr, "bad --override\n"); return 2; }
            lb_override_cp = (uint32_t)strtoul(argv[i], NULL, 16);
            lb_override_props = (uint8_t)cls;
            continue;
        }
#endif
        fprintf(stderr, "unknown or unsupported option %s\n", argv[i]);
        return 2;
    }
    FILE *f = fopen(argv[1], "r");
    if (!f) { perror(argv[1]); return 2; }
    static char line[MAXLINE], body[MAXLINE];
    unsigned long lineno = 0, total = 0, bad = 0;
    while (fgets(line, sizeof line, f)) {
        lineno++;
        if (!strchr(line, '\n') && !feof(f)) {
            printf("FAIL line %lu: longer than %d bytes\n", lineno, MAXLINE - 1);
            return 1;
        }
        char *hash = strchr(line, '#');
        size_t bl = hash ? (size_t)(hash - line) : strlen(line);
        memcpy(body, line, bl);
        body[bl] = 0;
        static uint32_t cp[MAXCP];
        static char want[MAXCP + 1];  // want[i]: before cp[i]; want[n]: at eot
        size_t n = 0, nw = 0;
        int ok = 1;
        for (char *p = body; *p;) {
            if (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') { p++; continue; }
            if (!strncmp(p, "\xC3\x97", 2)) { want[nw++] = 'x'; p += 2; continue; }  // U+00D7
            if (!strncmp(p, "\xC3\xB7", 2)) { want[nw++] = '/'; p += 2; continue; }  // U+00F7
            char *e;
            unsigned long v = strtoul(p, &e, 16);
            if (e == p || n >= MAXCP || nw != n + 1) { ok = 0; break; }
            cp[n++] = (uint32_t)v;
            p = e;
        }
        if (n == 0 && nw == 0 && ok) continue;  // comment or blank
        total++;
        if (!ok || nw != n + 1) {
            printf("FAIL line %lu: unparsable\n", lineno);
            bad++;
            continue;
        }
        static uint8_t got[MAXCP + 1];
        lb_breaks32(cp, n, got);
        // Same text as UTF-16 must give the same answer at scalar starts and
        // LB_NO before every trailing surrogate.
        static uint16_t u[2 * MAXCP];
        static size_t map[MAXCP + 1];
        int nu = utf16(cp, n, u, map);
        static uint8_t got16[2 * MAXCP + 1];
        lb_breaks16(u, (size_t)nu, got16);
        line[strcspn(line, "\n")] = 0;
        for (size_t i = 0; i <= n; i++) {
            char g = got[i] == LB_NO ? 'x' : '/';
            // LineBreakTest marks sot as x and eot as /.
            if (g != want[i]) {
                printf("FAIL line %lu: pos %zu expected %c got %c | %s\n", lineno, i, want[i], g, line);
                bad++;
                break;
            }
            if (got16[map[i]] != got[i] ||
                (i < n && map[i + 1] - map[i] == 2 && got16[map[i] + 1] != LB_NO)) {
                printf("FAIL line %lu: pos %zu utf16 differs from utf32 | %s\n", lineno, i, line);
                bad++;
                break;
            }
        }
    }
    fclose(f);
    if (total == 0) { printf("RESULT FAIL no test lines\n"); return 1; }
    printf("RESULT %s %lu/%lu\n", bad ? "FAIL" : "PASS", bad ? bad : total, total);
    return bad ? 1 : 0;
}
