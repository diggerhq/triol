// SPDX-License-Identifier: Apache-2.0
#include "../text.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

#define STR(s) ((TxString){u##s, sizeof(u##s)/sizeof(char16_t)-1})
#define RANGE(a,b) ((TxRange){a,b})

// Test doubles for the pending control, plain attributed input and metrics.
typedef struct { TxView editor; } TestView;
typedef struct { TxString plain; } TestAttributedString;
typedef struct { uint32_t unit; } TestFont;
static uint32_t advance(void *ctx, uint32_t ch) {
    return ch == 0x1f600 ? 2 : ((TestFont *)ctx)->unit;
}
static TestView host;
static TxView *v = &host.editor;
static TxLayout layout;

static void expect(TxString s, size_t start, size_t length) {
    assert(v->storage.length == s.length);
    assert(!memcmp(v->storage.data, s.data, s.length * sizeof(char16_t)));
    assert(v->storage.selection.start == start && v->storage.selection.length == length);
}

static int runs(void) {
    assert(tx_begin(v, STR(""), false));
    assert(tx_insert(v, STR("a")) && tx_insert(v, STR("b")));
    tx_break_typing(v);
    assert(tx_insert(v, STR("c")) && tx_insert(v, STR("d")));
    expect(STR("abcd"), 4, 0);
    assert(tx_undo(v));
    if (!v->storage.length) {
        puts("merged runs: expected ab after first undo, got empty");
        return 42;
    }
    expect(STR("ab"), 2, 0);
    assert(tx_undo(v) && !tx_undo(v));
    expect(STR(""), 0, 0);
    puts("typing ab|cd -> undo ab -> undo empty");
    return 0;
}

static void editing(void) {
    assert(tx_begin(v, STR("one 😀 one"), false));
    assert(!tx_select(v, RANGE(5,0)) && !tx_select(v, RANGE(4,1)));
    assert(!tx_select(v, RANGE(1,SIZE_MAX)));
    assert(!tx_find_next(v, STR("one"), false));
    assert(tx_find_next(v, STR("one"), true));
    expect(STR("one 😀 one"), 0, 3);
    assert(tx_find_next(v, STR("one"), false));
    expect(STR("one 😀 one"), 7, 3);
    assert(tx_insert(v, STR("two")));
    expect(STR("one 😀 two"), 10, 0);
    assert(tx_undo(v));
    expect(STR("one 😀 one"), 7, 3);
    assert(tx_insert(v, STR("")));
    expect(STR("one 😀 "), 7, 0);
    assert(tx_insert(v, ((TxString){v->storage.data, 3})));
    expect(STR("one 😀 one"), 10, 0);
    puts("find one at 0,7 -> replace -> undo restores selection 7+3");
}

static void composition(void) {
    TestAttributedString candidate = {STR("かな")};
    assert(tx_begin(v, STR("aXb"), true));
    assert(tx_select(v, RANGE(1,1)));
    assert(tx_mark(v, STR("k"), RANGE(1,0)));
    assert(tx_mark(v, candidate.plain, RANGE(0,2)));
    expect(STR("aかなb"), 1, 2);
    assert(!tx_mark(v, STR("😀"), RANGE(1,0)));
    assert(!tx_insert(v, STR("\n")));
    assert(v->mark.start == 1 && v->mark.length == 2);
    assert(tx_insert(v, STR("仮名")));
    expect(STR("a仮名b"), 3, 0);
    assert(!v->composing && tx_undo(v));
    expect(STR("aXb"), 1, 1);
    assert(tx_mark(v, STR("x"), RANGE(1,0)) && tx_undo(v));
    expect(STR("aXb"), 1, 1);
    assert(tx_mark(v, STR("z"), RANGE(1,0)));
    tx_unmark(v, true);
    expect(STR("azb"), 2, 0);
    assert(tx_undo(v) && !tx_undo(v));
    puts("field IME k -> かな -> 仮名 -> undo aXb; cancel and unmark pass");
}

static void lines(void) {
    TestFont font = {1};
    TxContainer c = {3, advance, &font};
    assert(tx_begin(v, STR("ab😀c\n"), false));
    assert(tx_layout(v, c, &layout) && layout.count == 3);
    const TxFragment *f = tx_fragment(v, &layout, 2);
    assert(f == layout.lines + 1 && f->characters.length == 4 && f->width == 3);
    assert(layout.lines[0].width == 2 && layout.lines[0].characters.length == 2);
    assert(tx_fragment(v, &layout, 6) == layout.lines + 2);
    assert(tx_insert(v, STR("d")) && !tx_fragment(v, &layout, 2));
    assert(tx_begin(v, STR("abcd"), true));
    assert(tx_layout(v, c, &layout) && layout.count == 1 && layout.lines[0].width == 4);
    font.unit = UINT32_MAX;
    assert(!tx_layout(v, c, &layout) && !tx_fragment(v, &layout, 0));
    puts("width 3 -> UTF16 lines 0+2 2+4 6+0; stale layout rejected");
}

static void limits(void) {
    char16_t full[TX_LIMIT];
    for (int i = 0; i < TX_LIMIT; ++i) full[i] = '\n';
    assert(tx_begin(v, ((TxString){full, TX_LIMIT}), false));
    TestFont font = {1};
    assert(tx_layout(v, ((TxContainer){1, advance, &font}), &layout));
    assert(layout.count == TX_LIMIT + 1);
    assert(!tx_insert(v, STR("x")) && !v->depth);
    assert(tx_begin(v, STR(""), false));
    char16_t bad = 0xd800;
    assert(!tx_insert(v, ((TxString){&bad,1})));
    for (int i = 0; i <= TX_HISTORY; ++i) {
        assert(tx_insert(v, STR("x")));
        tx_break_typing(v);
    }
    for (int i = 0; i < TX_HISTORY; ++i) assert(tx_undo(v));
    assert(!tx_undo(v));
    expect(STR("x"), 1, 0);
    puts("capacity, malformed input and history eviction pass");
}

static void trap(const char *record) {
    fputs(record, stdout);
    exit(0);
}

int main(void) {
    int status = runs();
    if (status) return status;
    editing();
    composition();
    lines();
    limits();
    tx_unsupported(7, trap);
}
