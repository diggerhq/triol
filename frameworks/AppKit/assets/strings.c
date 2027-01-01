/*
 * tassets: .strings and .stringsdict tables (ticket U12). Original C11.
 *
 * Xcode ships a string table as a binary plist, an XML plist or old-style
 * text (UTF-16 with BOM or UTF-8); String Catalogs (.xcstrings) compile to
 * the same .strings/.stringsdict outputs, so the runtime never reads JSON.
 * Plists go through the N05 decoder (tcoding.h).
 */
#include "assets.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "tcoding.h"

typedef struct entry {
    char *key;
    char *value;        /* .strings value, or NSStringLocalizedFormatKey */
    tc_value *dict;     /* stringsdict entry (+1), or NULL */
} entry;

struct ta_strings {
    entry *e;
    size_t n;
};

static entry *find(const ta_strings *t, const char *key) {
    for (size_t i = 0; i < t->n; i++)
        if (strcmp(t->e[i].key, key) == 0) return &t->e[i];
    return NULL;
}

/* Later duplicates replace earlier ones (dictionary semantics). Takes
 * ownership of key, value and dict. */
static int put(ta_strings *t, char *key, char *value, tc_value *dict) {
    entry *x = find(t, key);
    if (x) {
        free(key);
        free(x->value);
        if (x->dict) tc_release(x->dict);
        x->value = value;
        x->dict = dict;
        return TA_OK;
    }
    entry *ne = realloc(t->e, (t->n + 1) * sizeof *ne);
    if (!ne) { free(key); free(value); if (dict) tc_release(dict); return TA_ERR_NOMEM; }
    t->e = ne;
    t->e[t->n++] = (entry){key, value, dict};
    return TA_OK;
}

/* ---------------------------------------------------------------- text */

typedef struct sb { char *p; size_t n, cap; } sb;

static int sb_put(sb *b, const char *s, size_t n) {
    if (b->n + n + 1 > b->cap) {
        size_t cap = b->cap ? b->cap : 32;
        while (cap < b->n + n + 1) cap *= 2;
        char *np = realloc(b->p, cap);
        if (!np) return TA_ERR_NOMEM;
        b->p = np;
        b->cap = cap;
    }
    memcpy(b->p + b->n, s, n);
    b->n += n;
    b->p[b->n] = 0;
    return TA_OK;
}

static int sb_cp(sb *b, uint32_t cp) {
    char u[4];
    size_t n;
    if (cp >= 0xd800 && cp <= 0xdfff) cp = 0xfffd;
    if (cp < 0x80) { u[0] = (char)cp; n = 1; }
    else if (cp < 0x800) { u[0] = (char)(0xc0 | cp >> 6); u[1] = (char)(0x80 | (cp & 0x3f)); n = 2; }
    else if (cp < 0x10000) { u[0] = (char)(0xe0 | cp >> 12); u[1] = (char)(0x80 | (cp >> 6 & 0x3f)); u[2] = (char)(0x80 | (cp & 0x3f)); n = 3; }
    else { u[0] = (char)(0xf0 | cp >> 18); u[1] = (char)(0x80 | (cp >> 12 & 0x3f)); u[2] = (char)(0x80 | (cp >> 6 & 0x3f)); u[3] = (char)(0x80 | (cp & 0x3f)); n = 4; }
    return sb_put(b, u, n);
}

/* UTF-16 (BOM given) to UTF-8; unpaired surrogates become U+FFFD. */
static char *utf16_to_utf8(const uint8_t *p, size_t n, int big, size_t *outn) {
    sb b = {0};
    if (n % 2) return NULL;
    for (size_t i = 0; i < n; i += 2) {
        uint32_t u = big ? (uint32_t)(p[i] << 8 | p[i + 1]) : (uint32_t)(p[i + 1] << 8 | p[i]);
        if (u >= 0xd800 && u <= 0xdbff && i + 3 < n) {
            uint32_t l = big ? (uint32_t)(p[i + 2] << 8 | p[i + 3]) : (uint32_t)(p[i + 3] << 8 | p[i + 2]);
            if (l >= 0xdc00 && l <= 0xdfff) {
                u = 0x10000 + ((u - 0xd800) << 10) + (l - 0xdc00);
                i += 2;
            }
        }
        if (sb_cp(&b, u)) { free(b.p); return NULL; }
    }
    if (!b.p && sb_put(&b, "", 0)) return NULL;
    *outn = b.n;
    return b.p;
}

typedef struct lex { const char *p, *end; } lex;

static int skip_ws(lex *l) {
    while (l->p < l->end) {
        char ch = *l->p;
        if (ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' || ch == '\f' || ch == '\v') l->p++;
        else if (ch == '/' && l->end - l->p >= 2 && l->p[1] == '/') {
            while (l->p < l->end && *l->p != '\n') l->p++;
        } else if (ch == '/' && l->end - l->p >= 2 && l->p[1] == '*') {
            const char *q = l->p + 2;
            while (q + 1 < l->end && !(q[0] == '*' && q[1] == '/')) q++;
            if (q + 1 >= l->end) return TA_ERR_CORRUPT; /* unterminated comment */
            l->p = q + 2;
        } else break;
    }
    return TA_OK;
}

static int hexv(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static int unquoted_char(char c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
           c == '_' || c == '$' || c == '+' || c == '/' || c == ':' || c == '.' || c == '-';
}

/* Reads a quoted or unquoted string token into a fresh UTF-8 buffer. */
static int read_token(lex *l, char **out) {
    sb b = {0};
    int e = TA_ERR_CORRUPT;
    if (l->p >= l->end) return TA_ERR_CORRUPT;
    if (*l->p != '"') {
        const char *s = l->p;
        while (l->p < l->end && unquoted_char(*l->p)) l->p++;
        if (l->p == s) return TA_ERR_CORRUPT;
        if ((e = sb_put(&b, s, (size_t)(l->p - s)))) return e;
        *out = b.p;
        return TA_OK;
    }
    l->p++;
    uint32_t hi = 0; /* pending high surrogate from \U */
    for (;;) {
        if (l->p >= l->end) goto fail;
        char ch = *l->p++;
        if (ch == '"') break;
        if (ch != '\\') {
            if (hi) { if ((e = sb_cp(&b, 0xfffd))) goto fail; hi = 0; }
            if ((e = sb_put(&b, &ch, 1))) goto fail;
            continue;
        }
        if (l->p >= l->end) goto fail;
        char x = *l->p++;
        uint32_t cp;
        switch (x) {
        case 'n': cp = '\n'; break;
        case 't': cp = '\t'; break;
        case 'r': cp = '\r'; break;
        case 'a': cp = 7; break;
        case 'b': cp = 8; break;
        case 'f': cp = 12; break;
        case 'v': cp = 11; break;
        case 'U': case 'u': {
            cp = 0;
            for (int i = 0; i < 4; i++) {
                int h = l->p < l->end ? hexv(*l->p) : -1;
                if (h < 0) break; /* fewer than four digits is accepted */
                cp = cp << 4 | (uint32_t)h;
                l->p++;
            }
            break;
        }
        default:
            if (x >= '0' && x <= '7') {
                cp = (uint32_t)(x - '0');
                for (int i = 0; i < 2 && l->p < l->end && *l->p >= '0' && *l->p <= '7'; i++)
                    cp = cp << 3 | (uint32_t)(*l->p++ - '0');
                if (cp > 0x7f) { /* NeXTSTEP upper half: not mapped in this slice */
                    free(b.p);
                    return ta_unsupported("strings_nextstep_octal");
                }
            } else {
                cp = (uint8_t)x; /* \" \\ \' and any other char stand for themselves */
            }
        }
        if (hi) {
            if (cp >= 0xdc00 && cp <= 0xdfff) { cp = 0x10000 + ((hi - 0xd800) << 10) + (cp - 0xdc00); hi = 0; }
            else { if ((e = sb_cp(&b, 0xfffd))) goto fail; hi = 0; }
        }
        if (cp >= 0xd800 && cp <= 0xdbff) { hi = cp; continue; }
        if ((e = sb_cp(&b, cp))) goto fail;
    }
    if (hi && (e = sb_cp(&b, 0xfffd))) goto fail;
    if (!b.p && (e = sb_put(&b, "", 0))) goto fail;
    *out = b.p;
    return TA_OK;
fail:
    free(b.p);
    return e;
}

static int parse_text(ta_strings *t, const char *s, size_t n) {
    lex l = {s, s + n};
    int e, braces = 0;
    if ((e = skip_ws(&l))) return e;
    if (l.p < l.end && *l.p == '{') { braces = 1; l.p++; }
    for (;;) {
        if ((e = skip_ws(&l))) return e;
        if (l.p >= l.end) return braces ? TA_ERR_CORRUPT : TA_OK;
        if (braces && *l.p == '}') {
            l.p++;
            if ((e = skip_ws(&l))) return e;
            return l.p == l.end ? TA_OK : TA_ERR_CORRUPT;
        }
        char *key = NULL, *val = NULL;
        if ((e = read_token(&l, &key))) return e;
        if ((e = skip_ws(&l))) { free(key); return e; }
        if (l.p < l.end && *l.p == '=') {
            l.p++;
            if ((e = skip_ws(&l)) || (e = read_token(&l, &val))) { free(key); return e; }
            if ((e = skip_ws(&l))) { free(key); free(val); return e; }
        } else {
            val = strdup(key); /* "key"; means key = key */
            if (!val) { free(key); return TA_ERR_NOMEM; }
        }
        if (l.p >= l.end || *l.p != ';') { free(key); free(val); return TA_ERR_CORRUPT; }
        l.p++;
        if ((e = put(t, key, val, NULL))) return e;
    }
}

/* ---------------------------------------------------------------- plist */

static int is_plist(const uint8_t *p, size_t n) {
    if (n >= 6 && memcmp(p, "bplist", 6) == 0) return 1;
    size_t i = 0;
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) i = 3;
    while (i < n && (p[i] == ' ' || p[i] == '\n' || p[i] == '\r' || p[i] == '\t')) i++;
    return n - i >= 5 && memcmp(p + i, "<?xml", 5) == 0;
}

static int plist_dict(const uint8_t *p, size_t n, tc_value **out) {
    tc_error err;
    tc_value *v = tc_plist_read(p, n, NULL, &err);
    if (!v) return err.code == TC_ERR_UNSUPPORTED ? TA_ERR_UNSUPPORTED
                 : err.code == TC_ERR_NOMEM ? TA_ERR_NOMEM : TA_ERR_CORRUPT;
    if (tc_type_of(v) != TC_DICT) { tc_release(v); return TA_ERR_CORRUPT; }
    *out = v;
    return TA_OK;
}

ta_strings *ta_strings_load(const uint8_t *p, size_t n, int *err) {
    ta_strings *t = calloc(1, sizeof *t);
    int e = TA_ERR_NOMEM;
    if (!t) goto done;
    if (is_plist(p, n)) {
        tc_value *d;
        if ((e = plist_dict(p, n, &d))) goto done;
        for (size_t i = 0; i < tc_count(d) && !e; i++) {
            tc_value *k = tc_dict_key_at(d, i), *v = tc_dict_val_at(d, i);
            if (tc_type_of(k) != TC_STRING || tc_type_of(v) != TC_STRING) { e = TA_ERR_CORRUPT; break; }
            char *ks = tc_string_dup_utf8(k), *vs = tc_string_dup_utf8(v);
            if (!ks || !vs) { free(ks); free(vs); e = TA_ERR_NOMEM; break; }
            e = put(t, ks, vs, NULL);
        }
        tc_release(d);
        goto done;
    }
    if (n >= 2 && ((p[0] == 0xff && p[1] == 0xfe) || (p[0] == 0xfe && p[1] == 0xff))) {
        size_t un;
        char *u = utf16_to_utf8(p + 2, n - 2, p[0] == 0xfe, &un);
        if (!u) { e = n % 2 ? TA_ERR_CORRUPT : TA_ERR_NOMEM; goto done; }
        e = parse_text(t, u, un);
        free(u);
        goto done;
    }
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) { p += 3; n -= 3; }
    if (memchr(p, 0, n)) { e = TA_ERR_CORRUPT; goto done; } /* BOM-less UTF-16 is not guessed */
    e = parse_text(t, (const char *)p, n);
done:
    if (err) *err = e;
    if (e) { ta_strings_free(t); return NULL; }
    return t;
}

int ta_strings_add_dict(ta_strings *t, const uint8_t *p, size_t n) {
    tc_value *d;
    int e = plist_dict(p, n, &d);
    if (e) return e;
    for (size_t i = 0; i < tc_count(d) && !e; i++) {
        tc_value *k = tc_dict_key_at(d, i), *v = tc_dict_val_at(d, i);
        if (tc_type_of(k) != TC_STRING || tc_type_of(v) != TC_DICT) { e = TA_ERR_CORRUPT; break; }
        tc_value *fk = tc_dict_get_cstr(v, "NSStringLocalizedFormatKey");
        if (!fk || tc_type_of(fk) != TC_STRING) { e = TA_ERR_CORRUPT; break; }
        char *ks = tc_string_dup_utf8(k), *fs = tc_string_dup_utf8(fk);
        if (!ks || !fs) { free(ks); free(fs); e = TA_ERR_NOMEM; break; }
        e = put(t, ks, fs, tc_retain(v));
    }
    tc_release(d);
    return e;
}

void ta_strings_free(ta_strings *t) {
    if (!t) return;
    for (size_t i = 0; i < t->n; i++) {
        free(t->e[i].key);
        free(t->e[i].value);
        if (t->e[i].dict) tc_release(t->e[i].dict);
    }
    free(t->e);
    free(t);
}

size_t ta_strings_count(const ta_strings *t) { return t->n; }

char *ta_strings_lookup(const ta_strings *t, const char *key, const char *value) {
    const entry *x = find(t, key);
    return strdup(x ? x->value : value && *value ? value : key);
}

/* ---------------------------------------------------------------- plurals */

/* CLDR 44 cardinal rules for integer operands (v = 0, e = 0). */
const char *ta_plural_category(const char *lang, long long n) {
    char l[4] = {0};
    size_t k = 0;
    while (k < 3 && lang[k] && lang[k] != '-' && lang[k] != '_') { l[k] = lang[k] | 0x20; k++; }
    if (lang[k] && lang[k] != '-' && lang[k] != '_') return NULL;
    unsigned long long i = n < 0 ? (unsigned long long)(-(n + 1)) + 1 : (unsigned long long)n;
    unsigned long long m10 = i % 10, m100 = i % 100;
    int pt_pt = strcmp(l, "pt") == 0 && (strcmp(lang + k, "-PT") == 0 || strcmp(lang + k, "_PT") == 0);
    static const char *const one_other[] = {"en", "de", "nl", "sv", "nb", "no", "da", "fi", "et",
                                           "el", "hu", "tr", "bg", NULL};
    static const char *const other_only[] = {"ja", "zh", "ko", "th", "vi", "id", "ms", NULL};
    for (int j = 0; one_other[j]; j++)
        if (strcmp(l, one_other[j]) == 0) return i == 1 ? "one" : "other";
    for (int j = 0; other_only[j]; j++)
        if (strcmp(l, other_only[j]) == 0) return "other";
    int million = i != 0 && i % 1000000 == 0;
    if (strcmp(l, "fr") == 0 || (strcmp(l, "pt") == 0 && !pt_pt))
        return i <= 1 ? "one" : million ? "many" : "other";
    if (strcmp(l, "es") == 0 || strcmp(l, "it") == 0 || strcmp(l, "ca") == 0 || pt_pt)
        return i == 1 ? "one" : million ? "many" : "other";
    if (strcmp(l, "ru") == 0 || strcmp(l, "uk") == 0) {
        if (m10 == 1 && m100 != 11) return "one";
        if (m10 >= 2 && m10 <= 4 && !(m100 >= 12 && m100 <= 14)) return "few";
        return "many";
    }
    if (strcmp(l, "pl") == 0) {
        if (i == 1) return "one";
        if (m10 >= 2 && m10 <= 4 && !(m100 >= 12 && m100 <= 14)) return "few";
        return "many";
    }
    if (strcmp(l, "cs") == 0 || strcmp(l, "sk") == 0)
        return i == 1 ? "one" : (i >= 2 && i <= 4) ? "few" : "other";
    if (strcmp(l, "ar") == 0) {
        if (i == 0) return "zero";
        if (i == 1) return "one";
        if (i == 2) return "two";
        if (m100 >= 3 && m100 <= 10) return "few";
        if (m100 >= 11) return "many";
        return "other";
    }
    if (strcmp(l, "he") == 0) return i == 1 ? "one" : i == 2 ? "two" : "other";
    return NULL;
}

static int is_int_type(const char *t) {
    static const char *const ok[] = {"d", "i", "u", "ld", "li", "lu", "lld", "lli", "llu", "qd", "qu", NULL};
    for (int i = 0; ok[i]; i++)
        if (strcmp(t, ok[i]) == 0) return 1;
    return 0;
}

/* Picks the variant string for one %#@var@ reference. */
static int pick_variant(const tc_value *entry, const char *var, const char *lang,
                        long long count, char **out) {
    tc_value *rule = tc_dict_get_cstr(entry, var);
    if (!rule || tc_type_of(rule) != TC_DICT) return TA_ERR_CORRUPT;
    tc_value *st = tc_dict_get_cstr(rule, "NSStringFormatSpecTypeKey");
    if (!st || !tc_string_eq_cstr(st, "NSStringPluralRuleType")) return ta_unsupported("strings_spec_type");
    tc_value *vt = tc_dict_get_cstr(rule, "NSStringFormatValueTypeKey");
    if (vt) {
        char *s = tc_string_dup_utf8(vt);
        if (!s) return TA_ERR_NOMEM;
        int ok = is_int_type(s);
        free(s);
        if (!ok) return ta_unsupported("strings_value_type");
    }
    const char *cat = ta_plural_category(lang, count);
    if (!cat) return ta_unsupported("plural_lang");
    /* Hypothesis pending reference: an explicit "zero" entry is used for 0 in
     * every language, as observed in shipped apps, not only where CLDR has it. */
    tc_value *v = NULL;
    if (count == 0) v = tc_dict_get_cstr(rule, "zero");
    if (!v) v = tc_dict_get_cstr(rule, cat);
    if (!v) v = tc_dict_get_cstr(rule, "other");
    if (!v || tc_type_of(v) != TC_STRING) return TA_ERR_CORRUPT;
    *out = tc_string_dup_utf8(v);
    return *out ? TA_OK : TA_ERR_NOMEM;
}

/* Expands %#@var@ references (one level), then formats integer specifiers
 * with the single argument. */
static int expand(const tc_value *entry, const char *fmt, const char *lang,
                  long long count, int depth, sb *out) {
    int e, consumed = 0; /* top-level specifiers taking the next argument */
    for (const char *p = fmt; *p;) {
        if (*p != '%') {
            const char *q = strchr(p, '%');
            size_t n = q ? (size_t)(q - p) : strlen(p);
            if ((e = sb_put(out, p, n))) return e;
            p += n;
            continue;
        }
        p++;
        if (*p == '%') { if ((e = sb_put(out, "%", 1))) return e; p++; continue; }
        /* optional positional 1$ (only argument 1 exists) */
        int positional = 0;
        if (*p >= '1' && *p <= '9') {
            const char *q = p;
            while (*q >= '0' && *q <= '9') q++;
            if (*q == '$') {
                if (q - p != 1 || *p != '1') return ta_unsupported("strings_multi_arg");
                p = q + 1;
                positional = 1;
            }
        }
        /* Inside a variant the specifier formats that variable's argument. */
        if (depth == 0 && !positional && ++consumed > 1) return ta_unsupported("strings_multi_arg");
        if (p[0] == '#' && p[1] == '@') {
            const char *name = p + 2, *end = strchr(name, '@');
            if (!end || end == name) return TA_ERR_CORRUPT;
            if (depth > 0) return ta_unsupported("strings_nested_var");
            char var[TA_MAX_NAME + 1];
            if ((size_t)(end - name) > TA_MAX_NAME) return TA_ERR_CORRUPT;
            memcpy(var, name, (size_t)(end - name));
            var[end - name] = 0;
            char *v = NULL;
            if ((e = pick_variant(entry, var, lang, count, &v))) return e;
            e = expand(entry, v, lang, count, depth + 1, out);
            free(v);
            if (e) return e;
            p = end + 1;
            continue;
        }
        while (*p == 'l' || *p == 'q' || *p == 'h') p++;
        if (*p == 'd' || *p == 'i' || *p == 'u') {
            char num[32];
            if (*p == 'u' && count < 0) snprintf(num, sizeof num, "%llu", (unsigned long long)count);
            else snprintf(num, sizeof num, "%lld", count);
            if ((e = sb_put(out, num, strlen(num)))) return e;
            p++;
            continue;
        }
        return ta_unsupported("strings_format_spec");
    }
    return TA_OK;
}

char *ta_strings_plural(const ta_strings *t, const char *key, const char *lang,
                        long long count, int *err) {
    const entry *x = find(t, key);
    int e = TA_ERR_NOT_FOUND;
    sb out = {0};
    if (!x) goto fail;
    if (!x->dict) { e = TA_ERR_WRONG_KIND; goto fail; }
    if ((e = expand(x->dict, x->value, lang, count, 0, &out))) goto fail;
    if (!out.p && (e = sb_put(&out, "", 0))) goto fail;
    if (err) *err = TA_OK;
    return out.p;
fail:
    free(out.p);
    if (err) *err = e;
    return NULL;
}
