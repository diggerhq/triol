// SPDX-License-Identifier: Apache-2.0
#include "unicode.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unicode/utf16.h>

static bool check_breaks(char *row) {
    char16_t text[TS_TEXT_MAX];
    bool got[TS_TEXT_MAX + 1], expected[TS_TEXT_MAX + 1] = {0};
    int n = 0;
    for (char *p = strtok(row, " \t"); p; p = strtok(NULL, " \t")) {
        if (*p == '#')
            break;
        if (!strcmp(p, "÷"))
            expected[n] = true;
        else if (strcmp(p, "×")) {
            if (n > TS_TEXT_MAX - 2)
                return false;
            uint32_t c = strtoul(p, NULL, 16);
            U16_APPEND_UNSAFE(text, n, c);
        }
    }
    return ts_graphemes(text, n, got) && !memcmp(got, expected, (n + 1) * sizeof(bool));
}

static bool check_bidi(char *row) {
    static Bidi b;
    uint32_t text[TS_TEXT_MAX];
    bool removed[TS_TEXT_MAX];
    int n = 0;
    char *p = row;
    while (*p != ';') {
        if (n == TS_TEXT_MAX)
            return false;
        text[n++] = strtoul(p, &p, 16);
    }
    int dir = p[1] - '0', expected = p[3] - '0';
    p += 5;
    FriBidiParType base[] = {FRIBIDI_PAR_LTR, FRIBIDI_PAR_RTL, FRIBIDI_PAR_ON};
    if (!ts_bidi_resolve(&b, text, n, base[dir]) || FRIBIDI_IS_RTL(b.base) != expected ||
        !ts_bidi_reorder(&b, 0, n))
        return false;
    for (int i = 0; i < n; i++) {
        while (*p == ' ')
            p++;
        removed[i] = *p == 'x';
        if (removed[i])
            p++;
        else if (strtol(p, &p, 10) != b.level[i])
            return false;
    }
    if (*p++ != ';')
        return false;
    for (int i = 0; i < n; i++) {
        if (removed[b.order[i]])
            continue;
        char *end;
        if (strtol(p, &end, 10) != b.order[i] || end == p)
            return false;
        p = end;
    }
    return !*p || *p == '\n';
}

int main(int argc, char **argv) {
    int failures = 0;
    if (argc != 3)
        return 2;
    for (int i = 1; i <= 2; i++) {
        FILE *f = fopen(argv[i], "r");
        if (!f)
            return 2;
        char row[65536];
        int n = 0, line = 0;
        while (fgets(row, sizeof row, f)) {
            line++;
            if (*row == '#' || *row == '\n')
                continue;
            n++;
            if (!(i == 1 ? check_breaks(row) : check_bidi(row))) {
                if (failures++ < 4)
                    fprintf(stderr, "FAIL %s line %d\n", argv[i], line);
            }
        }
        if (ferror(f) || n != (i == 1 ? 1093 : 91707))
            return 2;
        fclose(f);
        printf("%s %d cases\n", i == 1 ? "GraphemeBreakTest" : "BidiCharacterTest", n);
    }
    printf("Unicode failures %d\n", failures);
    return failures != 0;
}
