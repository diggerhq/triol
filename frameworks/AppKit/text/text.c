// SPDX-License-Identifier: Apache-2.0
#include "text.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static bool high(char16_t c) { return c >= 0xd800 && c <= 0xdbff; }
static bool low(char16_t c) { return c >= 0xdc00 && c <= 0xdfff; }

static bool valid(TxString s, bool field) {
    if (s.length > TX_LIMIT || (s.length && !s.data)) return false;
    for (size_t i = 0; i < s.length; ++i) {
        char16_t c = s.data[i];
        if (field && (c == '\n' || c == '\r' || c == 0x2028 || c == 0x2029))
            return false;
        if (low(c)) return false;
        if (high(c) && (++i == s.length || !low(s.data[i]))) return false;
    }
    return true;
}

static bool inside(TxString s, TxRange r) {
    if (r.start > s.length || r.length > s.length - r.start) return false;
    size_t end = r.start + r.length;
    return (r.start == s.length || !low(s.data[r.start])) &&
           (end == s.length || !low(s.data[end]));
}

bool tx_begin(TxView *v, TxString s, bool field) {
    if (!valid(s, field)) return false;
    TxStorage initial = {.length = s.length, .selection = {s.length, 0}};
    if (s.length) memcpy(initial.data, s.data, s.length * sizeof(char16_t));
    memset(v, 0, sizeof *v);
    v->storage = initial;
    v->field = field;
    return true;
}

void tx_break_typing(TxView *v) { v->typing = false; }

bool tx_select(TxView *v, TxRange r) {
    TxStorage *s = &v->storage;
    if (v->composing || !inside((TxString){s->data, s->length}, r)) return false;
    tx_break_typing(v);
    s->selection = r;
    return true;
}

static void save(TxView *v, const TxStorage *s) {
    if (v->depth == TX_HISTORY) {
        --v->depth;
        memmove(v->history, v->history + 1, v->depth * sizeof *s);
    }
    v->history[v->depth++] = *s;
}

// Build the replacement separately so input may alias current storage.
// Composition updates always replace the entire provisional span.
static bool replace(TxView *v, TxString input, bool marking, TxRange caret) {
    TxStorage *s = &v->storage;
    TxRange target = v->composing ? v->mark : s->selection;
    if (!valid(input, v->field) || !inside(input, caret) ||
        input.length > TX_LIMIT - (s->length - target.length)) return false;
    if (!marking && !input.length && !target.length && !v->composing) return true;

    TxStorage next = {.length = s->length - target.length + input.length,
                      .selection = {target.start + caret.start, caret.length}};
    size_t end = target.start + target.length;
    memcpy(next.data, s->data, target.start * sizeof(char16_t));
    if (input.length)
        memcpy(next.data + target.start, input.data, input.length * sizeof(char16_t));
    memcpy(next.data + target.start + input.length, s->data + end,
           (s->length - end) * sizeof(char16_t));

    if (marking) {
        if (!v->composing) v->before_mark = *s;
        v->mark = (TxRange){target.start, input.length};
        tx_break_typing(v);
    } else {
        bool typing = !v->composing && !target.length && input.length;
        if (!typing || !v->typing) save(v, v->composing ? &v->before_mark : s);
        v->typing = typing;
        v->mark = (TxRange){0};
    }
    v->composing = marking;
    *s = next;
    ++v->revision;
    return true;
}

bool tx_insert(TxView *v, TxString s) {
    return replace(v, s, false, (TxRange){s.length, 0});
}

bool tx_mark(TxView *v, TxString s, TxRange caret) {
    return replace(v, s, true, caret);
}

void tx_unmark(TxView *v, bool commit) {
    if (!v->composing) return;
    if (commit) save(v, &v->before_mark);
    else {
        v->storage = v->before_mark;
        ++v->revision;
    }
    v->composing = false;
    v->mark = (TxRange){0};
}

bool tx_undo(TxView *v) {
    if (v->composing) tx_unmark(v, false);
    else if (v->depth) {
        v->storage = v->history[--v->depth];
        ++v->revision;
    } else return false;
    tx_break_typing(v);
    return true;
}

bool tx_find_next(TxView *v, TxString needle, bool wrap) {
    TxStorage *s = &v->storage;
    if (v->composing || !needle.length || !valid(needle, false) ||
        needle.length > s->length) return false;
    size_t start = s->selection.start + s->selection.length;
    for (size_t n = 0; n < s->length; ++n) {
        size_t i = start + n;
        if (i >= s->length && !wrap) break;
        i %= s->length;
        if (needle.length <= s->length - i &&
            !memcmp(s->data + i, needle.data, needle.length * sizeof(char16_t)))
            return tx_select(v, (TxRange){i, needle.length});
    }
    return false;
}

_Noreturn void tx_unsupported(uint64_t launch, TxTrap trap) {
    char record[64];
    snprintf(record, sizeof record, "T0 UNSUPPORTED %" PRIu64 " appkit_text\n", launch);
    trap(record);
    abort();
}
