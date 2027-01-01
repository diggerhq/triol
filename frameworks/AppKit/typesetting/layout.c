// SPDX-License-Identifier: Apache-2.0
// Paragraph layout over attribute runs, and incremental relayout.
#include "typesetting.h"
#include <string.h>

typedef struct {
    TsLine *lines;
    uint32_t *line_count, line_cap;
    TsSegment *segs;
    uint32_t *seg_count, seg_cap;
} Sink;

static bool lead(char16_t u) { return u >= 0xD800 && u <= 0xDBFF; }
static bool trail(char16_t u) { return u >= 0xDC00 && u <= 0xDFFF; }
static bool is_term(char16_t u) { return u == 0x0A || u == 0x0D || u == 0x2029 || u == 0x85; }

static uint32_t scalar_at(const char16_t *u, uint32_t n, uint32_t i) {
    if (lead(u[i]) && i + 1 < n && trail(u[i + 1]))
        return 0x10000 + ((uint32_t)(u[i] - 0xD800) << 10) + (u[i + 1] - 0xDC00);
    return u[i];
}

static TsBreakClass cls_at(const char16_t *u, uint32_t n, uint32_t i) {
    return ts_break_class(scalar_at(u, n, i));
}

// Units that hang past the trailing edge: spaces and line terminators.
static bool hanging(const char16_t *u, uint32_t n, uint32_t i) {
    TsBreakClass c = cls_at(u, n, i);
    return c == TS_LB_SP || c == TS_LB_BK || c == TS_LB_CR || c == TS_LB_LF || c == TS_LB_NL;
}

// True when a line may start at i (0 < i < n) without splitting a cluster.
static bool boundary(const TsLayout *L, const char16_t *u, uint32_t n, uint32_t i) {
    if (L->shaper.prepare) return L->clusters[i];
    if (i == 0 || i >= n) return true;
    if (trail(u[i]) && lead(u[i - 1])) return false;
    if (u[i - 1] == 0x200D || (u[i - 1] == 0x0D && u[i] == 0x0A)) return false;
    TsBreakClass c = cls_at(u, n, i);
    return c != TS_LB_CM && c != TS_LB_ZWJ;
}

static uint32_t next_boundary(const TsLayout *L, const char16_t *u, uint32_t n, uint32_t i) {
    do i++; while (i < n && !boundary(L, u, n, i));
    return i;
}

static uint32_t prev_boundary(const TsLayout *L, const char16_t *u, uint32_t n, uint32_t i) {
    do i--; while (i > 0 && !boundary(L, u, n, i));
    return i;
}

static uint32_t para_end(const TsText *t, uint32_t s, bool *lone_cr) {
    *lone_cr = false;
    for (uint32_t i = s; i < t->length; i++) {
        char16_t u = t->units[i];
        if (u == 0x0D) {
            if (i + 1 < t->length && t->units[i + 1] == 0x0A) return i + 2;
            *lone_cr = true;
            return i + 1;
        }
        if (is_term(u)) return i + 1;
    }
    return t->length;
}

static int32_t sum(const int32_t *adv, uint32_t from, uint32_t to) {
    int64_t w = 0;
    for (uint32_t i = from; i < to; i++) w += adv[i];
    return w > INT32_MAX ? INT32_MAX : (int32_t)w;
}

// End of the line starting at s for wrapping modes. `hard` is the end of
// the mandatory-break segment.
static uint32_t fit(const TsLayout *L, const char16_t *u, uint32_t n, uint32_t s,
                    uint32_t hard, int32_t avail, bool word, bool *emergency) {
    const int32_t *adv = L->advances;
    int64_t w = 0;
    uint32_t last = 0;
    for (uint32_t i = s; i < hard; i++) {
        if (L->shaper.prepare && !L->clusters[i]) continue;
        if (i > s && word && L->breaks[i] == TS_BREAK_ALLOWED) last = i;
        if (hanging(u, n, i) && (!L->shaper.prepare || L->clusters[i + 1])) { w += adv[i]; continue; }
        if (i > s && w + adv[i] > avail) {
            if (word && last > s) return last;
            uint32_t c = i;
            while (c > s && !boundary(L, u, n, c)) c--;
            if (c == s) c = next_boundary(L, u, n, i);
            if (c > hard) c = hard;
            *emergency = word;
            return c;
        }
        w += adv[i];
    }
    return hard;
}

typedef struct { uint32_t start, end; } Piece;

static TsLineMetrics attr_metrics(const TsLayout *L, const TsText *t, uint16_t a) {
    return L->metrics.line(L->metrics.context, t->attrs[a].font, t->attrs[a].size);
}

static void grow(TsLineMetrics *m, TsLineMetrics x) {
    if (x.ascent > m->ascent) m->ascent = x.ascent;
    if (x.descent > m->descent) m->descent = x.descent;
    if (x.leading > m->leading) m->leading = x.leading;
}

static TsStatus validate_advances(const TsLayout *L, uint32_t start, uint32_t end) {
    int64_t total = 0;
    for (uint32_t i = start; i < end; i++) {
        int32_t a = L->advances[i];
        if (a < 0 || (a && !L->clusters[i])) return TS_INVALID;
        total += a;
    }
    return total > INT32_MAX ? TS_OVERFLOW : TS_OK;
}

static TsStatus lay_para(TsLayout *L, const TsText *t, uint32_t ps, uint32_t pe,
                         bool lone_cr, TsParagraph *P, Sink *k) {
    const uint32_t n = pe - ps;
    const char16_t *u = t->units + ps;
    const uint16_t pattr = ts_attrs_at(t, ps);
    const TsParagraphStyle *st = &t->styles[t->attrs[pattr].style];
    const TsMetrics *m = &L->metrics;

    ts_breaks(u, n, L->breaks);
    // Per-unit attributes and advances, walking runs once.
    uint32_t run = 0, run_end = 0;
    while (run < t->run_count && run_end + t->runs[run].length <= ps)
        run_end += t->runs[run++].length;
    if (run < t->run_count) run_end += t->runs[run].length;
    for (uint32_t i = 0; i < n; i++) {
        while (ps + i >= run_end && run + 1 < t->run_count) run_end += t->runs[++run].length;
        uint16_t a = t->runs[run].attrs;
        L->unit_attrs[i] = a;
        L->advances[i] = 0;
        if (L->shaper.prepare) continue;
        if (trail(u[i]) && i > 0 && lead(u[i - 1])) continue;
        TsBreakClass c = cls_at(u, n, i);
        if (c == TS_LB_BK || c == TS_LB_CR || c == TS_LB_LF || c == TS_LB_NL) continue;
        int32_t adv = m->advance(m->context, t->attrs[a].font, t->attrs[a].size, scalar_at(u, n, i));
        L->advances[i] = adv < 0 ? 0 : adv;
    }
    if (L->shaper.prepare && n) {
        TsStatus status = L->shaper.prepare(L->shaper.context, t, (TsRange){ps, n},
                                            L->clusters, L->advances);
        if (status != TS_OK) return status;
        if (!L->clusters[0] || !L->clusters[n]) return TS_INVALID;
        for (uint32_t i = 1; i < n; i++) {
            if (!L->clusters[i]) {
                if (L->breaks[i] == TS_BREAK_MANDATORY) return TS_INVALID;
                L->unit_attrs[i] = L->unit_attrs[i - 1];
            } else if (trail(u[i]) && lead(u[i - 1])) return TS_INVALID;
        }
        status = validate_advances(L, 0, n);
        if (status != TS_OK) return status;
    }
    const int32_t *adv = L->advances;

    *P = (TsParagraph){ps, n, 0, 0, st->spacing_before, lone_cr ? TS_PARA_LONE_CR : 0u,
                       *k->line_count, 0};
    const bool wrap = st->mode == TS_WRAP_WORD || st->mode == TS_WRAP_CHAR;
    const bool truncate = st->mode >= TS_TRUNCATE_HEAD;
    int32_t y = 0;
    uint32_t s = 0;
    do {
        int32_t head = s == 0 ? st->first_head_indent : st->head_indent;
        int32_t right = st->tail_indent > 0 ? st->tail_indent : L->width + st->tail_indent;
        int32_t avail = right - head > 0 ? right - head : 0;
        uint32_t hard = n;
        for (uint32_t i = s + 1; i < n; i++)
            if (L->breaks[i] == TS_BREAK_MANDATORY) { hard = i; break; }
        bool emergency = false;
        uint32_t e = wrap ? fit(L, u, n, s, hard, avail, st->mode == TS_WRAP_WORD, &emergency)
                          : hard;
        if (L->shaper.line && e > s) {
            TsStatus status = L->shaper.line(L->shaper.context, t, (TsRange){ps, n},
                                             (TsRange){ps + s, e - s}, L->advances + s);
            if (status != TS_OK) return status;
            status = validate_advances(L, s, e);
            if (status != TS_OK) return status;
        }
        uint32_t ce = e;
        while (ce > s && hanging(u, n, ce - 1)) {
            if (L->shaper.prepare && !L->clusters[ce - 1]) {
                // CRLF is a single hanging cluster.
                if (u[ce - 1] != '\n' || ce - s < 2 || u[ce - 2] != '\r') break;
                ce--;
            }
            ce--;
        }
        int32_t width = sum(adv, s, ce);

        TsLine line = {s, e - s, 0, y, 0, 0, 0, 0, 0, 0, *k->seg_count, 0};
        if (emergency) line.flags |= TS_LINE_EMERGENCY;
        Piece pieces[3];
        uint32_t npieces = 0, ellipsis_at = 3;
        int32_t ell = 0;
        if (truncate && width > avail) {
            line.flags |= TS_LINE_TRUNCATED;
            ell = m->advance(m->context, t->attrs[pattr].font, t->attrs[pattr].size, 0x2026);
            if (ell < 0) ell = 0;
            int32_t budget = avail - ell > 0 ? avail - ell : 0;
            uint32_t c1 = s, c2 = ce;
            int32_t w1 = 0, w2 = 0;
            int32_t front = st->mode == TS_TRUNCATE_TAIL ? budget
                          : st->mode == TS_TRUNCATE_MIDDLE ? budget / 2 : 0;
            while (st->mode != TS_TRUNCATE_HEAD && c1 < ce) {
                uint32_t nb = next_boundary(L, u, n, c1);
                int32_t cw = sum(adv, c1, nb);
                if (w1 + cw > front) break;
                w1 += cw;
                c1 = nb;
            }
            if (st->mode != TS_TRUNCATE_TAIL) {
                int32_t back = budget - w1;
                while (c2 > c1) {
                    uint32_t pb = prev_boundary(L, u, n, c2);
                    if (pb < c1) break;
                    int32_t cw = sum(adv, pb, c2);
                    if (w2 + cw > back) break;
                    w2 += cw;
                    c2 = pb;
                }
            }
            while (c1 > s && cls_at(u, n, c1 - 1) == TS_LB_SP) c1--;
            while (c2 < ce && cls_at(u, n, c2) == TS_LB_SP &&
                   (!L->shaper.prepare || L->clusters[c2 + 1])) c2++;
            line.elided_start = c1;
            line.elided_length = c2 - c1;
            if (c1 > s) pieces[npieces++] = (Piece){s, c1};
            ellipsis_at = npieces;
            if (c2 < e) pieces[npieces++] = (Piece){c2, e};
            width = sum(adv, s, c1) + ell + sum(adv, c2, ce);
        } else {
            if (!wrap && width > avail) line.flags |= TS_LINE_CLIPPED;
            if (e > s) pieces[npieces++] = (Piece){s, e};
        }

        // Justification: stretch interior spaces of wrapped, non-final lines.
        uint32_t spaces = 0;
        int32_t extra = 0;
        if (st->alignment == TS_ALIGN_JUSTIFIED && wrap && e < hard && width < avail) {
            for (uint32_t i = s; i < ce; i++)
                if (cls_at(u, n, i) == TS_LB_SP) spaces++;
            if (spaces) { extra = avail - width; width = avail; }
        }

        // Segments: split visible pieces at attribute changes.
        int32_t x = 0;
        uint32_t seen = 0;
        for (uint32_t p = 0; p <= npieces; p++) {
            if (p == ellipsis_at) {
                if (*k->seg_count >= k->seg_cap) return TS_OVERFLOW;
                k->segs[(*k->seg_count)++] = (TsSegment){line.elided_start, 0, x, ell, pattr, TS_SEG_ELLIPSIS};
                line.seg_count++;
                x += ell;
            }
            if (p == npieces) break;
            for (uint32_t i = pieces[p].start; i < pieces[p].end;) {
                uint32_t j = i;
                int32_t w = 0;
                while (j < pieces[p].end && L->unit_attrs[j] == L->unit_attrs[i]) {
                    w += adv[j];
                    if (extra && j < ce && cls_at(u, n, j) == TS_LB_SP) {
                        w += extra / (int32_t)spaces + (seen < (uint32_t)extra % spaces ? 1 : 0);
                        seen++;
                    }
                    j++;
                }
                if (*k->seg_count >= k->seg_cap) return TS_OVERFLOW;
                k->segs[(*k->seg_count)++] = (TsSegment){i, j - i, x, w, L->unit_attrs[i], 0};
                line.seg_count++;
                x += w;
                i = j;
            }
        }

        // Vertical metrics over the units the line shows (and its ellipsis).
        TsLineMetrics lm = {0, 0, 0};
        bool any = false;
        uint16_t last = 0;
        for (uint32_t i = s; i < e; i++) {
            if (i >= line.elided_start && i < line.elided_start + line.elided_length) continue;
            if (!any || L->unit_attrs[i] != last) {
                last = L->unit_attrs[i];
                grow(&lm, attr_metrics(L, t, last));
                any = true;
            }
        }
        if (!any || (line.flags & TS_LINE_TRUNCATED)) grow(&lm, attr_metrics(L, t, pattr));
        int32_t natural = lm.ascent + lm.descent + lm.leading;
        int32_t h = natural;
        if (st->min_line_height > 0 && h < st->min_line_height) h = st->min_line_height;
        if (st->max_line_height > 0 && h > st->max_line_height) h = st->max_line_height;
        int32_t base = h - lm.descent - lm.leading;
        line.height = h;
        line.baseline = base < 0 ? 0 : base;
        line.width = width;
        int32_t slack = avail - width;
        line.x = head + (slack <= 0 ? 0
                         : st->alignment == TS_ALIGN_RIGHT ? slack
                         : st->alignment == TS_ALIGN_CENTER ? slack / 2 : 0);

        if (*k->line_count >= k->line_cap) return TS_OVERFLOW;
        k->lines[(*k->line_count)++] = line;
        P->line_count++;
        y += h;
        s = e;
        if (s < n) y += st->line_spacing;
    } while (s < n);
    P->height = y + st->spacing_after;
    return TS_OK;
}

// Lays out paragraphs from `from` until a paragraph boundary at or after
// `to`. The empty final paragraph is added only when `last` says the range
// replaces the final paragraph; otherwise it lies outside the range.
static TsStatus lay_range(TsLayout *L, const TsText *t, uint32_t from, uint32_t to, bool last,
                          TsParagraph *paras, uint32_t *np, Sink *k, uint32_t *reached) {
    uint32_t s = from;
    for (;;) {
        bool lone_cr = false;
        uint32_t e;
        if (s == t->length) {
            if (!last || (s > 0 && !is_term(t->units[s - 1]))) break;
            e = s;
        } else if (s >= to) {
            break;
        } else {
            e = para_end(t, s, &lone_cr);
        }
        if (*np >= TS_PARA_MAX) return TS_OVERFLOW;
        TsStatus st = lay_para(L, t, s, e, lone_cr, &paras[*np], k);
        if (st != TS_OK) return st;
        (*np)++;
        if (e == s) break;  // the empty final paragraph
        s = e;
    }
    *reached = s;
    return TS_OK;
}

static void place(TsLayout *L) {
    int32_t top = 0;
    for (uint32_t i = 0; i < L->para_count; i++) {
        top += i ? L->paras[i].before : 0;
        L->paras[i].y = top;
        top += L->paras[i].height;
    }
    L->height = top;
}

static void clear(TsLayout *L) {
    L->para_count = L->line_count = L->seg_count = 0;
    L->height = 0;
    L->text_length = 0;
}

TsStatus ts_layout(TsLayout *L, const TsText *t, int32_t width, TsMetrics m) {
    return ts_layout_shaped(L, t, width, m, (TsShaper){0});
}

TsStatus ts_layout_shaped(TsLayout *L, const TsText *t, int32_t width, TsMetrics m, TsShaper shaper) {
    clear(L);
    if (!!shaper.prepare != !!shaper.line) return TS_INVALID;
    L->shaper = shaper;
    if (width <= 0 || !m.advance || !m.line) return TS_INVALID;
    L->width = width;
    L->metrics = m;
    uint32_t np = 0, nl = 0, ns = 0, reached = 0;
    Sink k = {L->lines, &nl, TS_LINE_MAX, L->segs, &ns, TS_SEG_MAX};
    TsStatus s = lay_range(L, t, 0, t->length, true, L->paras, &np, &k, &reached);
    if (s != TS_OK) return s;
    L->para_count = np;
    L->line_count = nl;
    L->seg_count = ns;
    L->text_length = t->length;
    place(L);
    L->stats = (TsLayoutStats){np, {0, t->length}, 0};
    return TS_OK;
}

// Largest paragraph index whose start is <= offset.
static uint32_t para_for(const TsLayout *L, uint32_t offset) {
    uint32_t lo = 0, hi = L->para_count;
    while (hi - lo > 1) {
        uint32_t mid = lo + (hi - lo) / 2;
        if (L->paras[mid].start <= offset) lo = mid;
        else hi = mid;
    }
    return lo;
}

TsStatus ts_relayout(TsLayout *L, const TsText *t, TsEdit edit) {
    uint32_t a = edit.replaced.start, old_len = L->text_length;
    if (L->para_count == 0 || a > old_len || edit.replaced.length > old_len - a ||
        (uint64_t)old_len - edit.replaced.length + edit.inserted != t->length) {
        clear(L);
        return TS_INVALID;
    }
    uint32_t b = a + edit.replaced.length;
    int64_t delta = (int64_t)edit.inserted - edit.replaced.length;
    uint32_t p0 = para_for(L, a), p1 = para_for(L, b);
    // A lone CR before the edit may pair with an LF that now follows it.
    if (p0 > 0 && a == L->paras[p0].start && (L->paras[p0 - 1].flags & TS_PARA_LONE_CR)) p0--;

    uint32_t np, nl, ns, from = L->paras[p0].start;
    for (;;) {
        uint32_t old_end = L->paras[p1].start + L->paras[p1].length;
        uint32_t to = (uint32_t)(old_end + delta), reached = 0;
        np = nl = ns = 0;
        Sink k = {L->scratch_lines, &nl, TS_LINE_MAX, L->scratch_segs, &ns, TS_SEG_MAX};
        TsStatus s = lay_range(L, t, from, to, p1 + 1 == L->para_count, L->scratch_paras, &np, &k, &reached);
        if (s != TS_OK) { clear(L); return s; }
        if (reached == to) break;
        // A paragraph now runs past the old region: take in the next one.
        if (p1 + 1 >= L->para_count) { clear(L); return TS_INVALID; }
        p1++;
    }

    uint32_t ko = p1 - p0 + 1;
    uint32_t lf = L->paras[p0].line_first;
    uint32_t ll = L->paras[p1].line_first + L->paras[p1].line_count - lf;
    uint32_t sf = L->lines[lf].seg_first;
    uint32_t sl = L->lines[lf + ll - 1].seg_first + L->lines[lf + ll - 1].seg_count - sf;
    if (L->para_count - ko + np > TS_PARA_MAX || L->line_count - ll + nl > TS_LINE_MAX ||
        L->seg_count - sl + ns > TS_SEG_MAX) {
        clear(L);
        return TS_OVERFLOW;
    }
    uint32_t tail_p = L->para_count - (p1 + 1);
    uint32_t tail_l = L->line_count - (lf + ll);
    uint32_t tail_s = L->seg_count - (sf + sl);
    memmove(&L->paras[p0 + np], &L->paras[p1 + 1], tail_p * sizeof L->paras[0]);
    memmove(&L->lines[lf + nl], &L->lines[lf + ll], tail_l * sizeof L->lines[0]);
    memmove(&L->segs[sf + ns], &L->segs[sf + sl], tail_s * sizeof L->segs[0]);
    for (uint32_t i = 0; i < np; i++) {
        L->paras[p0 + i] = L->scratch_paras[i];
        L->paras[p0 + i].line_first += lf;
    }
    for (uint32_t i = 0; i < nl; i++) {
        L->lines[lf + i] = L->scratch_lines[i];
        L->lines[lf + i].seg_first += sf;
    }
    memcpy(&L->segs[sf], L->scratch_segs, ns * sizeof L->segs[0]);
    // Later paragraphs keep their fragments; only their anchors move.
    for (uint32_t i = p0 + np; i < p0 + np + tail_p; i++) {
        L->paras[i].start = (uint32_t)(L->paras[i].start + delta);
        L->paras[i].line_first = L->paras[i].line_first + nl - ll;
    }
    for (uint32_t i = lf + nl; i < lf + nl + tail_l; i++)
        L->lines[i].seg_first = L->lines[i].seg_first + ns - sl;
    L->para_count = L->para_count - ko + np;
    L->line_count = L->line_count - ll + nl;
    L->seg_count = L->seg_count - sl + ns;
    L->text_length = t->length;
    place(L);
    uint32_t end = np ? L->paras[p0 + np - 1].start + L->paras[p0 + np - 1].length : from;
    L->stats = (TsLayoutStats){np, {from, end - from}, L->para_count - np};
    return TS_OK;
}

static uint32_t para_of_line(const TsLayout *L, uint32_t line) {
    uint32_t lo = 0, hi = L->para_count;
    while (hi - lo > 1) {
        uint32_t mid = lo + (hi - lo) / 2;
        if (L->paras[mid].line_first <= line) lo = mid;
        else hi = mid;
    }
    return lo;
}

bool ts_line_at(const TsLayout *L, uint32_t index, TsLine *out) {
    if (index >= L->line_count) return false;
    const TsParagraph *p = &L->paras[para_of_line(L, index)];
    *out = L->lines[index];
    out->start += p->start;
    out->y += p->y;
    if (out->elided_length) out->elided_start += p->start;
    return true;
}

bool ts_segment_at(const TsLayout *L, uint32_t line, uint32_t index, TsSegment *out) {
    TsLine ln;
    if (!ts_line_at(L, line, &ln) || index >= ln.seg_count) return false;
    const TsParagraph *p = &L->paras[para_of_line(L, line)];
    *out = L->segs[ln.seg_first + index];
    out->start += p->start;
    out->x += ln.x;
    return true;
}

uint32_t ts_line_for_offset(const TsLayout *L, uint32_t offset) {
    if (L->line_count == 0) return 0;
    const TsParagraph *p = &L->paras[para_for(L, offset)];
    uint32_t rel = offset - p->start, best = p->line_first;
    for (uint32_t i = p->line_first; i < p->line_first + p->line_count; i++)
        if (L->lines[i].start <= rel) best = i;
    return best;
}
