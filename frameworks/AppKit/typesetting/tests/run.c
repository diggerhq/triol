// SPDX-License-Identifier: Apache-2.0
// Vector runner: tests/linebreak.txt (UAX #14 pair cases) and
// tests/layout.txt (line fragments, paragraph style, incremental edits),
// then a seeded edit fuzz comparing incremental and full layout.
// Exit 0 when every vector passes; the first failure names its vector.
#include "stub_metrics.h"
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define FAIL(...) do { printf("FAIL "); printf(__VA_ARGS__); printf("\n"); failures++; } while (0)

static uint32_t encode(uint32_t c, char16_t *out) {
    if (c < 0x10000) { out[0] = (char16_t)c; return 1; }
    c -= 0x10000;
    out[0] = (char16_t)(0xD800 + (c >> 10));
    out[1] = (char16_t)(0xDC00 + (c & 0x3FF));
    return 2;
}

// ------------------------------------------------------------- linebreak

static void run_linebreak(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) { FAIL("cannot open %s", path); return; }
    char buf[1024];
    unsigned count = 0;
    while (fgets(buf, sizeof buf, f)) {
        char *p = buf;
        while (isspace((unsigned char)*p)) p++;
        if (!*p || *p == '#') continue;
        char name[128];
        int used;
        if (sscanf(p, "%127s%n", name, &used) != 1) continue;
        p += used;
        char16_t units[256];
        uint32_t starts[128], n = 0, ns = 0;
        char expect[128];
        TsBreak got[256];
        bool bad = false;
        for (;;) {
            char tok[32];
            if (sscanf(p, "%31s%n", tok, &used) != 1 || tok[0] == '#') break;
            p += used;
            if (strlen(tok) == 1 && strchr("x/!", tok[0])) {
                if (ns == 0 || ns > 127) { bad = true; break; }
                expect[ns] = tok[0];
                continue;
            }
            if (ns >= 127 || n + 2 > 256) { bad = true; break; }
            starts[ns++] = n;
            expect[ns] = 0;
            n += encode((uint32_t)strtoul(tok, NULL, 16), units + n);
        }
        if (bad || ns == 0 || expect[ns] != '/') { FAIL("linebreak %s: malformed vector", name); continue; }
        ts_breaks(units, n, got);
        char seen[128];
        for (uint32_t k = 1; k < ns; k++)
            seen[k] = got[starts[k]] == TS_BREAK_NO ? 'x' : got[starts[k]] == TS_BREAK_ALLOWED ? '/' : '!';
        for (uint32_t k = 1; k < ns; k++) {
            if (seen[k] != expect[k]) {
                FAIL("linebreak %s: before scalar %u expected %c got %c", name, k, expect[k], seen[k]);
                bad = true;
                break;
            }
        }
        count++;
        if (!bad) printf("ok linebreak %s\n", name);
    }
    fclose(f);
    printf("linebreak vectors: %u\n", count);
}

// ---------------------------------------------------------------- layout

static TsText text, scratch_text;
static TsLayout layout, full;
static StubMetrics stub, full_stub;

static uint32_t unescape(const char *s, char16_t *out, uint32_t cap) {
    uint32_t n = 0;
    while (*s && *s != '"' && n + 2 <= cap) {
        uint32_t c = (unsigned char)*s++;
        if (c == '\\') {
            char e = *s++;
            if (e == 'n') c = '\n';
            else if (e == 'r') c = '\r';
            else if (e == 't') c = '\t';
            else if (e == 'u' || e == 'U') {
                char hex[9] = {0};
                int len = e == 'u' ? 4 : 6;
                memcpy(hex, s, (size_t)len);
                s += len;
                c = (uint32_t)strtoul(hex, NULL, 16);
            } else c = (unsigned char)e;
        }
        n += encode(c, out + n);
    }
    return n;
}

static const char *quoted(const char *p) {
    const char *q = strchr(p, '"');
    return q ? q + 1 : NULL;
}

typedef struct {
    TsLine line;
    uint32_t seg_count;
    TsSegment segs[16];
} Expect;
static Expect expect[64];
static uint32_t nexpect;

static void print_line(const TsLayout *L, uint32_t i) {
    TsLine ln;
    ts_line_at(L, i, &ln);
    printf("  line %u %u %d %d %d %d %d %u", ln.start, ln.length, ln.x, ln.y, ln.width,
           ln.height, ln.baseline, ln.flags);
    if (ln.elided_length) printf(" %u %u", ln.elided_start, ln.elided_length);
    printf("\n");
    for (uint32_t s = 0; s < ln.seg_count; s++) {
        TsSegment g;
        ts_segment_at(L, i, s, &g);
        printf("    seg %u %u %d %d %u%s\n", g.start, g.length, g.x, g.width, g.attrs,
               g.flags & TS_SEG_ELLIPSIS ? " e" : "");
    }
}

static void check_expect(const char *name, const char *when) {
    if (!nexpect) return;
    bool ok = layout.line_count == nexpect;
    if (!ok) FAIL("layout %s %s: expected %u lines got %u", name, when, nexpect, layout.line_count);
    for (uint32_t i = 0; ok && i < nexpect; i++) {
        TsLine g, *e = &expect[i].line;
        ts_line_at(&layout, i, &g);
        if (g.start != e->start || g.length != e->length || g.x != e->x || g.y != e->y ||
            g.width != e->width || g.height != e->height || g.baseline != e->baseline ||
            g.flags != e->flags || g.elided_start != e->elided_start ||
            g.elided_length != e->elided_length) {
            FAIL("layout %s %s: line %u expected %u %u %d %d %d %d %d %u %u %u got %u %u %d %d %d %d %d %u %u %u",
                 name, when, i, e->start, e->length, e->x, e->y, e->width, e->height, e->baseline,
                 e->flags, e->elided_start, e->elided_length, g.start, g.length, g.x, g.y, g.width,
                 g.height, g.baseline, g.flags, g.elided_start, g.elided_length);
            ok = false;
            break;
        }
        if (!expect[i].seg_count) continue;
        if (g.seg_count != expect[i].seg_count) {
            FAIL("layout %s %s: line %u expected %u segments got %u", name, when, i,
                 expect[i].seg_count, g.seg_count);
            ok = false;
            break;
        }
        for (uint32_t s = 0; s < g.seg_count; s++) {
            TsSegment a, *b = &expect[i].segs[s];
            ts_segment_at(&layout, i, s, &a);
            if (a.start != b->start || a.length != b->length || a.x != b->x ||
                a.width != b->width || a.attrs != b->attrs || a.flags != b->flags) {
                FAIL("layout %s %s: line %u segment %u expected %u %u %d %d %u got %u %u %d %d %u",
                     name, when, i, s, b->start, b->length, b->x, b->width, b->attrs, a.start,
                     a.length, a.x, a.width, a.attrs);
                ok = false;
                break;
            }
        }
    }
    if (!ok) {
        printf("  observed:\n");
        for (uint32_t i = 0; i < layout.line_count; i++) print_line(&layout, i);
    }
    nexpect = 0;
}

// Incremental layout must equal a fresh full layout, field for field.
static bool same_as_full(const char *name, const char *when) {
    TsStatus s = ts_layout(&full, &text, layout.width, stub_metrics(&full_stub));
    if (s != TS_OK) { FAIL("layout %s %s: full layout status %d", name, when, s); return false; }
    if (full.para_count != layout.para_count || full.line_count != layout.line_count ||
        full.height != layout.height) {
        FAIL("layout %s %s: incremental differs from full (paragraphs %u/%u lines %u/%u height %d/%d)",
             name, when, layout.para_count, full.para_count, layout.line_count, full.line_count,
             layout.height, full.height);
        return false;
    }
    for (uint32_t i = 0; i < full.para_count; i++) {
        const TsParagraph *a = &layout.paras[i], *b = &full.paras[i];
        if (a->start != b->start || a->length != b->length || a->y != b->y ||
            a->height != b->height || a->line_count != b->line_count) {
            FAIL("layout %s %s: incremental differs from full at paragraph %u", name, when, i);
            return false;
        }
    }
    for (uint32_t i = 0; i < full.line_count; i++) {
        TsLine a, b;
        ts_line_at(&layout, i, &a);
        ts_line_at(&full, i, &b);
        a.seg_first = b.seg_first = 0;
        if (memcmp(&a, &b, sizeof a) != 0) {
            FAIL("layout %s %s: incremental differs from full at line %u", name, when, i);
            return false;
        }
        for (uint32_t k = 0; k < a.seg_count; k++) {
            TsSegment x, y;
            ts_segment_at(&layout, i, k, &x);
            ts_segment_at(&full, i, k, &y);
            if (memcmp(&x, &y, sizeof x) != 0) {
                FAIL("layout %s %s: incremental differs from full at line %u segment %u", name, when, i, k);
                return false;
            }
        }
    }
    return true;
}

static bool parse_style(const char *p, TsParagraphStyle *s) {
    char align[16], mode[16];
    int v[9];
    if (sscanf(p, "%15s %15s %d %d %d %d %d %d %d %d", align, mode, &v[0], &v[1], &v[2],
               &v[3], &v[4], &v[5], &v[6], &v[7]) != 10) return false;
    static const char *aligns[] = {"left", "right", "center", "justified", "natural"};
    static const char *modes[] = {"word", "char", "clip", "head", "tail", "middle"};
    s->alignment = (TsAlignment)99;
    s->mode = (TsLineBreakMode)99;
    for (int i = 0; i < 5; i++) if (!strcmp(align, aligns[i])) s->alignment = (TsAlignment)i;
    for (int i = 0; i < 6; i++) if (!strcmp(mode, modes[i])) s->mode = (TsLineBreakMode)i;
    s->first_head_indent = v[0];
    s->head_indent = v[1];
    s->tail_indent = v[2];
    s->line_spacing = v[3];
    s->spacing_before = v[4];
    s->spacing_after = v[5];
    s->min_line_height = v[6];
    s->max_line_height = v[7];
    return s->alignment != 99 && s->mode != 99;
}

static void run_layout(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) { FAIL("cannot open %s", path); return; }
    char buf[2048], name[128] = "";
    unsigned vectors = 0, edits = 0;
    int32_t width = 0;
    bool laid = false;
    uint32_t edit_no = 0, lineno = 0;
    int before = failures;
    while (fgets(buf, sizeof buf, f)) {
        lineno++;
        char *p = buf, word[32];
        int used;
        while (isspace((unsigned char)*p)) p++;
        if (!*p || *p == '#' || sscanf(p, "%31s%n", word, &used) != 1) continue;
        p += used;
        char when[32];
        snprintf(when, sizeof when, edit_no ? "after edit %u" : "initial", edit_no);
        if (!strcmp(word, "vector")) {
            sscanf(p, "%127s", name);
            ts_text_init(&text);
            laid = false;
            edit_no = 0;
            nexpect = 0;
            before = failures;
            vectors++;
        } else if (!strcmp(word, "width")) {
            width = atoi(p);
        } else if (!strcmp(word, "style")) {
            TsParagraphStyle s;
            uint16_t id;
            if (!parse_style(p, &s) || ts_add_style(&text, s, &id) != TS_OK)
                FAIL("layout %s: bad style at line %u", name, lineno);
        } else if (!strcmp(word, "attr")) {
            unsigned font, size, style;
            uint16_t id;
            if (sscanf(p, "%u %u %u", &font, &size, &style) != 3 ||
                ts_add_attrs(&text, (TsAttributes){font, size, (uint16_t)style}, &id) != TS_OK)
                FAIL("layout %s: bad attr at line %u", name, lineno);
        } else if (!strcmp(word, "typing")) {
            text.typing_attrs = (uint16_t)atoi(p);
        } else if (!strcmp(word, "text")) {
            unsigned a = (unsigned)strtoul(p, &p, 10);
            const char *q = quoted(p);
            char16_t u[1024];
            uint32_t n = q ? unescape(q, u, 1024) : 0;
            TsRange end = {text.length, 0};
            if (!q || ts_replace(&text, end, u, n, (uint16_t)a, NULL) != TS_OK)
                FAIL("layout %s: bad text at line %u", name, lineno);
        } else if (!strcmp(word, "line") || !strcmp(word, "seg") || !strcmp(word, "edit") ||
                   !strcmp(word, "relaid") || !strcmp(word, "end")) {
            if (!laid) {
                TsStatus s = ts_layout(&layout, &text, width, stub_metrics(&stub));
                if (s != TS_OK) FAIL("layout %s: status %d", name, s);
                laid = true;
            }
            if (!strcmp(word, "line")) {
                Expect *e = &expect[nexpect++];
                memset(e, 0, sizeof *e);
                TsLine *l = &e->line;
                int got = sscanf(p, "%u %u %d %d %d %d %d %u %u %u", &l->start, &l->length, &l->x,
                                 &l->y, &l->width, &l->height, &l->baseline, &l->flags,
                                 &l->elided_start, &l->elided_length);
                if (got != 8 && got != 10) FAIL("layout %s: bad line at %u", name, lineno);
            } else if (!strcmp(word, "seg")) {
                Expect *e = &expect[nexpect - 1];
                TsSegment *g = &e->segs[e->seg_count++];
                char flag[4] = "";
                unsigned attrs;
                sscanf(p, "%u %u %d %d %u %3s", &g->start, &g->length, &g->x, &g->width, &attrs, flag);
                g->attrs = (uint16_t)attrs;
                g->flags = flag[0] == 'e' ? TS_SEG_ELLIPSIS : 0;
            } else if (!strcmp(word, "edit")) {
                check_expect(name, when);
                char kind[16];
                unsigned start, len, a;
                if (sscanf(p, "%15s %u %u %u", kind, &start, &len, &a) != 4) {
                    FAIL("layout %s: bad edit at line %u", name, lineno);
                    continue;
                }
                TsEdit e;
                TsStatus s;
                if (!strcmp(kind, "replace")) {
                    char16_t u[1024];
                    const char *q = quoted(p);
                    uint32_t n = q ? unescape(q, u, 1024) : 0;
                    s = ts_replace(&text, (TsRange){start, len}, u, n, (uint16_t)a, &e);
                } else {
                    s = ts_set_attrs(&text, (TsRange){start, len}, (uint16_t)a, &e);
                }
                edit_no++;
                edits++;
                snprintf(when, sizeof when, "after edit %u", edit_no);
                if (s != TS_OK) { FAIL("layout %s %s: edit status %d", name, when, s); continue; }
                stub_metrics(&stub);
                s = ts_relayout(&layout, &text, e);
                if (s != TS_OK) { FAIL("layout %s %s: relayout status %d", name, when, s); continue; }
                printf("  %s %s: relaid %u paragraph(s) [%u,+%u), reused %u, %llu advance calls\n",
                       name, when, layout.stats.paragraphs, layout.stats.units.start,
                       layout.stats.units.length, layout.stats.reused,
                       (unsigned long long)stub.advance_calls);
                same_as_full(name, when);
            } else if (!strcmp(word, "relaid")) {
                unsigned np, st, len;
                long long calls = -1;
                int got = sscanf(p, "%u %u %u %lld", &np, &st, &len, &calls);
                if (got < 3 || layout.stats.paragraphs != np || layout.stats.units.start != st ||
                    layout.stats.units.length != len ||
                    (got == 4 && (long long)stub.advance_calls != calls))
                    FAIL("layout %s %s: expected relayout of %u paragraph(s) [%u,+%u) %lld calls, got %u [%u,+%u) %llu calls",
                         name, when, np, st, len, calls, layout.stats.paragraphs,
                         layout.stats.units.start, layout.stats.units.length,
                         (unsigned long long)stub.advance_calls);
            } else {  // end
                check_expect(name, when);
                if (failures == before) printf("ok layout %s (%u edits)\n", name, edit_no);
            }
        } else {
            FAIL("layout: unknown directive %s at line %u", word, lineno);
        }
    }
    fclose(f);
    printf("layout vectors: %u, edits: %u\n", vectors, edits);
}

// ------------------------------------------------------------------ fuzz

static uint64_t rng = 0x5eed2027u;
static uint32_t next(uint32_t n) {
    rng = rng * 6364136223846793005ull + 1442695040888963407ull;
    return (uint32_t)((rng >> 33) % n);
}

static void run_fuzz(unsigned rounds) {
    static const char *pieces[] = {"a", "word ", "  ", "\n", "\r", "\r\n", "\\u2029",
                                   "\\u00A0", "-", "(x)", "12.5%", "\\u3042\\u3041",
                                   "\\U01F466\\U01F3FB", "\\u0301", "\\u2028", "!?",
                                   "longerwordthanaline", "\\u200B", "\\U01F1E6\\U01F1E8"};
    ts_text_init(&text);
    TsParagraphStyle styles[] = {
        {TS_ALIGN_LEFT, TS_WRAP_WORD, 0, 0, 0, 0, 0, 0, 0, 0},
        {TS_ALIGN_JUSTIFIED, TS_WRAP_WORD, 20, 5, -10, 3, 4, 6, 0, 0},
        {TS_ALIGN_CENTER, TS_TRUNCATE_MIDDLE, 0, 0, 0, 0, 0, 0, 15, 0},
        {TS_ALIGN_RIGHT, TS_WRAP_CHAR, 0, 10, 90, 2, 0, 0, 0, 11},
        {TS_ALIGN_NATURAL, TS_TRUNCATE_TAIL, 0, 0, 0, 0, 0, 0, 0, 0},
    };
    uint16_t sid[5], aid[8];
    for (int i = 0; i < 5; i++) ts_add_style(&text, styles[i], &sid[i]);
    for (int i = 0; i < 8; i++)
        ts_add_attrs(&text, (TsAttributes){(uint32_t)(i % 3), 8 + 2 * (uint32_t)i, sid[i % 5]}, &aid[i]);
    // Seed: 40 paragraphs of mixed styles and runs.
    for (uint32_t i = 0; i < 40; i++) {
        char16_t u[64];
        uint32_t n = unescape(i % 7 == 6 ? "\\u2029" : "para text with some words in it\\n", u, 64);
        ts_replace(&text, (TsRange){text.length, 0}, u, n, aid[i % 8], NULL);
    }
    if (ts_layout(&layout, &text, 100, stub_metrics(&stub)) != TS_OK) { FAIL("fuzz: initial layout"); return; }
    unsigned bad = 0, max_paras = 0;
    uint64_t inc_calls = 0, full_calls = 0;
    for (unsigned r = 0; r < rounds && !bad; r++) {
        TsEdit e;
        TsStatus s;
        uint32_t start = text.length ? next(text.length + 1) : 0;
        uint32_t room = text.length - start, len = room ? next(room < 3 ? room + 1 : 3) : 0;
        if (room && next(10) == 0) len = next(room < 40 ? room + 1 : 40);
        if (next(5) == 0) {
            s = ts_set_attrs(&text, (TsRange){start, len}, aid[next(8)], &e);
        } else {
            char16_t u[64];
            uint32_t n = unescape(pieces[next(sizeof pieces / sizeof pieces[0])], u, 64);
            if (next(3) == 0) n = 0;
            if (text.length > 4000) { start = 0; len = text.length / 2; n = 0; }
            s = ts_replace(&text, (TsRange){start, len}, u, n, aid[next(8)], &e);
        }
        if (s == TS_INVALID) continue;  // split surrogate pair: rejected as designed
        if (s != TS_OK) { FAIL("fuzz round %u: edit status %d", r, s); bad++; break; }
        stub_metrics(&stub);
        s = ts_relayout(&layout, &text, e);
        inc_calls += stub.advance_calls;
        if (s != TS_OK) { FAIL("fuzz round %u: relayout status %d", r, s); bad++; break; }
        if (layout.stats.paragraphs > max_paras) max_paras = layout.stats.paragraphs;
        char when[32];
        snprintf(when, sizeof when, "round %u", r);
        if (!same_as_full("fuzz", when)) bad++;
        full_calls += full_stub.advance_calls;
    }
    if (!bad)
        printf("ok fuzz %u edits, final length %u, %u paragraphs; advance calls incremental %llu vs full %llu; max paragraphs per relayout %u\n",
               rounds, text.length, layout.para_count, (unsigned long long)inc_calls,
               (unsigned long long)full_calls, max_paras);
}

int main(int argc, char **argv) {
    const char *dir = argc > 1 ? argv[1] : "tests";
    char path[512];
    snprintf(path, sizeof path, "%s/linebreak.txt", dir);
    run_linebreak(path);
    snprintf(path, sizeof path, "%s/layout.txt", dir);
    run_layout(path);
    run_fuzz(3000);
    (void)scratch_text;
    printf(failures ? "RESULT FAIL %d\n" : "RESULT PASS\n", failures);
    return failures ? 1 : 0;
}
