// SPDX-License-Identifier: Apache-2.0
#include "objc/encoding.h"

typedef unsigned long long Wide;
typedef struct objc_struct_layout Layout;
typedef struct {
    unsigned size, align;
    bool bitfield;
} Type;

#define LIMIT 2147483647u
#define MAX_DEPTH 64

static Wide round_up(Wide n, Wide unit)
{
    return (n + unit - 1) & ~(unit - 1);
}

static unsigned qualifier(char c)
{
    switch (c) {
    case 'r': return _F_CONST;
    case 'n': return _F_IN;
    case 'N': return _F_INOUT;
    case 'o': return _F_OUT;
    case 'O': return _F_BYCOPY;
    case 'R': return _F_BYREF;
    case 'V': return _F_ONEWAY;
    case '!': return _F_GCINVISIBLE;
    default: return 0;
    }
}

unsigned objc_get_type_qualifiers(const char *p)
{
    unsigned flags = 0;
    while (p && qualifier(*p)) flags |= qualifier(*p++);
    return flags;
}

const char *objc_skip_type_qualifiers(const char *p)
{
    while (p && qualifier(*p)) ++p;
    return p;
}

const char *objc_skip_offset(const char *p)
{
    if (!p) return 0;
    if (*p == '+' || *p == '-') ++p;
    while (*p >= '0' && *p <= '9') ++p;
    return p;
}

static const char *number(const char *p, unsigned *out)
{
    if (*p < '0' || *p > '9') return 0;
    Wide n = 0;
    do {
        n = n * 10 + (*p++ - '0');
        if (n > LIMIT) return 0;
    } while (*p >= '0' && *p <= '9');
    *out = n;
    return p;
}

static const char *unquote(const char *p)
{
    if (*p != '"') return p;
    do ++p; while (*p && *p != '"');
    return *p ? p + 1 : 0;
}

static const char *members(const char *p, char end)
{
    while (*p && *p != '=' && *p != end) ++p;
    return *p == '=' ? p + 1 : p;
}

static const char *parse(const char *, Type *, unsigned);

// Keep the cursor in bits until a non-bitfield member or the tail.
// Darwin bN loses its storage type. Model unsigned int allocation units.
static bool place(Layout *l, bool is_union, unsigned depth)
{
    Type t;
    l->field = unquote(l->cursor);
    l->cursor = parse(l->field, &t, depth);
    if (!l->cursor || !t.align) return false;
    Wide start = is_union ? 0 : l->bits;
    if (t.bitfield) {
        if (!t.size || start % 32 + t.size > 32) start = round_up(start, 32);
    } else {
        start = round_up(start, 8ull * t.align);
    }
    Wide end = start + (t.bitfield ? t.size : 8ull * t.size);
    if (end > 8ull * LIMIT) return false;
    l->offset = start / 8;
    if (end > l->bits) l->bits = end;
    if (t.align > l->alignment) l->alignment = t.align;
    return true;
}

static Wide total(const Layout *l)
{
    return round_up((l->bits + 7) / 8, l->alignment);
}

static const char *parse(const char *p, Type *t, unsigned depth)
{
    p = objc_skip_type_qualifiers(p);
    if (!p || !*p || depth >= MAX_DEPTH) return 0;
    char code = *p++;
    unsigned n;
    Type inner;
    switch (code) {
    case 'c': case 'C': case 'B': n = 1; break;
    case 's': case 'S': n = 2; break;
    case 'i': case 'I': case 'l': case 'L': case 'f': n = 4; break;
    case 'q': case 'Q': case 'd': case 'D':
    case '#': case ':': case '*': case '%': n = 8; break;
    case 't': case 'T': n = 16; break;
    case 'v': *t = (Type){0, 1, false}; return p;
    case '?': *t = (Type){0}; return p;
    case '@':
        *t = (Type){8, 8, false};
        if (*p == '?') return p + 1;
        return unquote(p);
    case '^':
        *t = (Type){8, 8, false};
        return parse(p, &inner, depth + 1);
    case 'j':
        if (*p != 'd' && *p != 'f' && *p != 'D') return 0;
        p = parse(p, t, depth + 1);
        if (p) t->size *= 2;
        return p;
    case 'b':
        p = number(p, &n);
        if (!p || n > 32) return 0;
        *t = (Type){n, n ? 4u : 1u, true};
        return p;
    case '[':
        p = number(p, &n);
        p = parse(p, &inner, depth + 1);
        if (!p || *p != ']' || !inner.align || inner.bitfield ||
            (Wide)n * inner.size > LIMIT) return 0;
        *t = (Type){n * inner.size, inner.align, false};
        return p + 1;
    case '{': case '(': {
        char close = code == '{' ? '}' : ')';
        Layout l = {.cursor = members(p, close), .alignment = 1};
        if (*l.cursor == close && l.cursor[-1] != '=') {
            *t = (Type){0}; // Opaque record, valid as a pointee.
            return l.cursor + 1;
        }
        while (*l.cursor != close)
            if (!place(&l, code == '(', depth + 1)) return 0;
        if (total(&l) > LIMIT) return 0;
        *t = (Type){total(&l), l.alignment, false};
        return l.cursor + 1;
    }
    default: return 0;
    }
    *t = (Type){n, n, false};
    return p;
}

const char *objc_skip_typespec(const char *p)
{
    Type t;
    return parse(p, &t, 0);
}

const char *objc_skip_argspec(const char *p)
{
    return objc_skip_offset(objc_skip_typespec(p));
}

static int measure(const char *p, unsigned unit)
{
    Type t;
    if (!parse(p, &t, 0) || !t.align || t.bitfield) return -1;
    if (!unit) return t.align;
    Wide size = round_up(t.size, unit);
    return size > LIMIT ? -1 : (int)size;
}

int objc_sizeof_type(const char *p) { return measure(p, 1); }
int objc_alignof_type(const char *p) { return measure(p, 0); }
int objc_aligned_size(const char *p) { return measure(p, 1); }
int objc_promoted_size(const char *p) { return measure(p, 8); }

void objc_layout_structure(const char *p, Layout *l)
{
    p = objc_skip_type_qualifiers(p);
    *l = (Layout){.alignment = 1};
    if (p && *p == '{' && objc_sizeof_type(p) >= 0)
        l->cursor = members(p + 1, '}');
}

bool objc_layout_structure_next_member(Layout *l)
{
    return l->cursor && *l->cursor != '}' && place(l, false, 1);
}

void objc_layout_structure_get_info(Layout *l, unsigned *offset, unsigned *align,
                                    const char **type)
{
    if (offset) *offset = l->offset;
    if (align) *align = l->alignment;
    if (type) *type = l->field;
}

void objc_layout_finish_structure(Layout *l, unsigned *size, unsigned *align)
{
    while (objc_layout_structure_next_member(l)) {}
    if (size) *size = l->cursor ? total(l) : 0;
    if (align) *align = l->cursor ? l->alignment : 0;
}
