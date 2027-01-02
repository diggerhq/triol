/*
 * U12 host test. Test configuration only. Usage: test DIR
 * DIR holds the fixtures and vectors.json written by tests/mkcar.py.
 *
 * The grader compares each lookup with the hand-written expectation. The
 * negative controls run the same grader over deliberately wrong lookups and
 * require it to fail; a grader that cannot fail proves nothing.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "assets.h"
#include "tcoding.h"
#include "appearance_stub.h"

static int failures;
#define CHECK(cond, ...) do { if (!(cond)) { failures++; printf("FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } } while (0)

static char dir[4096];

static uint8_t *slurp(const char *name, size_t *n) {
    char path[4200];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *f = fopen(path, "rb");
    if (!f) { printf("FAIL cannot open %s\n", path); exit(2); }
    fseek(f, 0, SEEK_END);
    long len = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *p = malloc(len > 0 ? (size_t)len : 1);
    if (!p || fread(p, 1, (size_t)len, f) != (size_t)len) exit(2);
    fclose(f);
    *n = (size_t)len;
    return p;
}

static char last_unsupported[64];
static int unsupported_calls;
static void hook(const char *what) {
    snprintf(last_unsupported, sizeof last_unsupported, "%s", what);
    unsupported_calls++;
}

/* ---- JSON helpers over N05 values ---- */
static tc_value *J(const tc_value *d, const char *k) { return tc_dict_get_cstr(d, k); }
static const char *S(const tc_value *d, const char *k, char *buf, size_t n) {
    tc_value *v = J(d, k);
    if (!v || tc_type_of(v) != TC_STRING) return NULL;
    char *s = tc_string_dup_utf8(v);
    snprintf(buf, n, "%s", s);
    free(s);
    return buf;
}
static long long I(const tc_value *d, const char *k) { return tc_int_value(J(d, k)); }

static const char *status_name(int e) {
    switch (e) {
    case TA_OK: return "ok";
    case TA_ERR_NOT_FOUND: return "not_found";
    case TA_ERR_WRONG_KIND: return "wrong_kind";
    case TA_ERR_UNSUPPORTED: return "unsupported";
    case TA_ERR_CORRUPT: return "corrupt";
    default: return "other";
    }
}

/* ---- catalog grading ---- */
typedef int (*image_fn)(const ta_catalog *, const char *, const ta_query *, ta_image *);
typedef int (*color_fn)(const ta_catalog *, const char *, const ta_query *, ta_color *);

/* Returns the number of vectors whose observed result differs. */
static int grade_catalog(const ta_catalog *cat, const tc_value *vecs, image_fn img,
                         color_fn col, int verbose) {
    int bad = 0;
    for (size_t i = 0; i < tc_count(vecs); i++) {
        const tc_value *v = tc_array_get(vecs, i);
        char kind[16], name[64], app[96], status[32], want_u[64], label[96];
        S(v, "kind", kind, sizeof kind);
        S(v, "name", name, sizeof name);
        S(v, "status", status, sizeof status);
        /* The appearance travels through the U10 seam stub. */
        stub_appearance_set(S(v, "appearance", app, sizeof app) ? app : NULL);
        ta_query q = {stub_appearance_current(), (uint16_t)I(v, "scale"),
                      (uint16_t)I(v, "idiom"), (uint16_t)I(v, "gamut")};
        unsupported_calls = 0;
        last_unsupported[0] = 0;
        int ok = 1, e;
        char why[160] = "";
        if (strcmp(kind, "image") == 0) {
            ta_image im;
            e = img(cat, name, &q, &im);
            if (strcmp(status_name(e), status) != 0) { ok = 0; snprintf(why, sizeof why, "status %s", status_name(e)); }
            else if (e == TA_OK) {
                char *hex = NULL;
                tc_value *hv = J(v, "bgra");
                char *want = tc_string_dup_utf8(hv);
                size_t nb = (size_t)im.width * im.height * 4;
                hex = malloc(nb * 2 + 1);
                for (size_t k = 0; k < nb; k++) sprintf(hex + k * 2, "%02x", im.bgra[k]);
                hex[nb * 2] = 0;
                S(v, "rendition", label, sizeof label);
                if (im.width != I(v, "width") || im.height != I(v, "height")) { ok = 0; snprintf(why, sizeof why, "size %ux%u", im.width, im.height); }
                else if (im.scale != I(v, "rscale")) { ok = 0; snprintf(why, sizeof why, "scale %u", im.scale); }
                else if (im.appearance != I(v, "appearance_id")) { ok = 0; snprintf(why, sizeof why, "appearance id %u", im.appearance); }
                else if (strcmp(im.rendition_name, label) != 0) { ok = 0; snprintf(why, sizeof why, "rendition %s", im.rendition_name); }
                else if (strcmp(hex, want) != 0) { ok = 0; snprintf(why, sizeof why, "pixels differ"); }
                free(hex);
                free(want);
                ta_image_free(&im);
            }
        } else {
            ta_color c;
            e = col(cat, name, &q, &c);
            if (strcmp(status_name(e), status) != 0) { ok = 0; snprintf(why, sizeof why, "status %s", status_name(e)); }
            else if (e == TA_OK) {
                tc_value *comps = J(v, "components");
                if (c.colorspace != I(v, "colorspace")) { ok = 0; snprintf(why, sizeof why, "colorspace %u", c.colorspace); }
                else if (c.ncomponents != tc_count(comps)) { ok = 0; snprintf(why, sizeof why, "components %u", c.ncomponents); }
                else
                    for (size_t k = 0; k < c.ncomponents; k++)
                        if (c.components[k] != tc_real_value(tc_array_get(comps, k))) { /* exact: stored f64 */
                            ok = 0;
                            snprintf(why, sizeof why, "component %zu = %.17g", k, c.components[k]);
                        }
            }
        }
        if (ok && strcmp(status, "unsupported") == 0) {
            S(v, "unsupported", want_u, sizeof want_u);
            if (unsupported_calls != 1 || strcmp(last_unsupported, want_u) != 0) {
                ok = 0;
                snprintf(why, sizeof why, "trap %d x '%s'", unsupported_calls, last_unsupported);
            }
        }
        if (!ok) {
            bad++;
            if (verbose) printf("  mismatch %s %s appearance=%s scale=%lld: %s\n", kind, name,
                                q.appearance ? q.appearance : "-", I(v, "scale"), why);
        }
    }
    return bad;
}

/* Negative control: an appearance-blind lookup, the bug the ticket names. */
static int image_ignore_appearance(const ta_catalog *c, const char *n, const ta_query *q, ta_image *o) {
    ta_query l = *q;
    l.appearance = NULL;
    return ta_image_named(c, n, &l, o);
}
static int color_ignore_appearance(const ta_catalog *c, const char *n, const ta_query *q, ta_color *o) {
    ta_query l = *q;
    l.appearance = NULL;
    return ta_color_named(c, n, &l, o);
}
/* Negative control: one wrong pixel byte must be caught. */
static int image_one_bad_byte(const ta_catalog *c, const char *n, const ta_query *q, ta_image *o) {
    int e = ta_image_named(c, n, q, o);
    if (e == TA_OK && strcmp(n, "Badge") == 0) o->bgra[o->width * 4 + 1] ^= 1;
    return e;
}

static void test_catalog(const tc_value *root) {
    size_t n;
    uint8_t *car = slurp("Assets.car", &n);
    int e;
    ta_catalog *cat = ta_catalog_open(car, n, &e);
    CHECK(cat && e == TA_OK, "open Assets.car: %d", e);
    if (!cat) { free(car); return; }
    printf("catalog: %zu facets, %u renditions, dark id %d\n", ta_catalog_facet_count(cat),
           ta_catalog_rendition_count(cat), ta_appearance_id(cat, "NSAppearanceNameDarkAqua"));
    CHECK(ta_catalog_facet_count(cat) == 7, "facets");

    const tc_value *vecs = J(root, "catalog");
    int bad = grade_catalog(cat, vecs, ta_image_named, ta_color_named, 1);
    CHECK(bad == 0, "positive: %d of %zu catalog vectors mismatched", bad, tc_count(vecs));
    printf("positive catalog vectors: %zu, mismatches %d\n", tc_count(vecs), bad);

    int neg = grade_catalog(cat, vecs, image_ignore_appearance, color_ignore_appearance, 0);
    CHECK(neg >= 6, "negative control (appearance-blind lookup) not caught: %d", neg);
    printf("negative control appearance-blind lookup: %d mismatches (caught=%s)\n", neg, neg >= 6 ? "yes" : "NO");
    neg = grade_catalog(cat, vecs, image_one_bad_byte, ta_color_named, 0);
    CHECK(neg == 8, "negative control (one pixel byte) caught %d", neg);
    printf("negative control one wrong pixel byte: %d mismatches (caught=%s)\n", neg, neg == 8 ? "yes" : "NO");
    ta_catalog_close(cat);

    /* Damaged stores: every truncation and every single-byte flip must give an
     * error or a clean lookup, never a crash (run under ASan/UBSan in CI). */
    int opened = 0, rejected = 0;
    for (size_t cut = 0; cut < n; cut++) {
        ta_catalog *c = ta_catalog_open(car, cut, &e);
        if (c) { opened++; ta_catalog_close(c); } else rejected++;
    }
    CHECK(opened == 0, "truncated store opened (%d)", opened);
    uint8_t *mut = malloc(n);
    int clean = 0, errs = 0;
    ta_set_unsupported_hook(hook);
    for (size_t i = 0; i < n; i++) {
        memcpy(mut, car, n);
        mut[i] ^= 0x5a;
        ta_catalog *c = ta_catalog_open(mut, n, &e);
        if (!c) { errs++; continue; }
        const char *names[] = {"Badge", "Accent", "Padded", "Idioms", "Ink"};
        for (int k = 0; k < 5; k++) {
            ta_image im;
            ta_color col;
            ta_query q = {"NSAppearanceNameDarkAqua", 2, 0, 0};
            if (ta_image_named(c, names[k], &q, &im) == TA_OK) ta_image_free(&im);
            (void)ta_color_named(c, names[k], &q, &col);
        }
        ta_catalog_close(c);
        clean++;
    }
    printf("damage: %d truncations rejected; %zu byte flips -> %d open errors, %d opened and looked up\n",
           rejected, n, errs, clean);
    free(mut);

    memcpy(car, "BOMStorf", 8);
    CHECK(!ta_catalog_open(car, n, &e) && e == TA_ERR_CORRUPT, "bad magic");
    free(car);

    const tc_value *badcars = J(root, "car_bad");
    for (size_t i = 0; i < tc_count(badcars); i++) {
        char *f = tc_string_dup_utf8(tc_array_get(badcars, i));
        uint8_t *p = slurp(f, &n);
        ta_catalog *c = ta_catalog_open(p, n, &e);
        CHECK(!c && e == TA_ERR_CORRUPT, "%s must be corrupt, got %d", f, e);
        printf("%s rejected: %s\n", f, status_name(e));
        ta_catalog_close(c);
        free(p);
        free(f);
    }
}

/* ---- strings ---- */

static ta_strings *load_table(const char *f, int *e) {
    size_t n;
    uint8_t *p = slurp(f, &n);
    ta_strings *t = ta_strings_load(p, n, e);
    free(p);
    return t;
}

static void test_strings(const tc_value *root) {
    const tc_value *tables = J(root, "strings_tables"), *want = J(root, "strings");
    for (size_t i = 0; i < tc_count(tables); i++) {
        char *f = tc_string_dup_utf8(tc_array_get(tables, i));
        int e;
        ta_strings *t = load_table(f, &e);
        CHECK(t, "%s: load %d", f, e);
        if (t) {
            int bad = 0;
            CHECK(ta_strings_count(t) == tc_count(want), "%s: count %zu", f, ta_strings_count(t));
            for (size_t k = 0; k < tc_count(want); k++) {
                char *key = tc_string_dup_utf8(tc_dict_key_at(want, k));
                char *exp = tc_string_dup_utf8(tc_dict_val_at(want, k));
                char *got = ta_strings_lookup(t, key, NULL);
                if (strcmp(got, exp) != 0) { bad++; printf("  %s[%s] = '%s'\n", f, key, got); }
                free(key); free(exp); free(got);
            }
            CHECK(bad == 0, "%s: %d values differ", f, bad);
            printf("strings %s: %zu entries, mismatches %d\n", f, ta_strings_count(t), bad);
            ta_strings_free(t);
        }
        free(f);
    }

    const tc_value *badf = J(root, "strings_bad");
    for (size_t i = 0; i < tc_count(badf); i++) {
        char *f = tc_string_dup_utf8(tc_array_get(badf, i));
        int e;
        ta_strings *t = load_table(f, &e);
        CHECK(!t && e == TA_ERR_CORRUPT, "%s must be corrupt, got %d", f, e);
        printf("strings %s rejected: %s\n", f, status_name(e));
        free(f);
    }

    /* merged table: text .strings + .stringsdict */
    int e;
    ta_strings *t = load_table("text-utf8.strings", &e);
    size_t n;
    uint8_t *p = slurp("Localizable.stringsdict", &n);
    CHECK(t && ta_strings_add_dict(t, p, n) == TA_OK, "add stringsdict");
    free(p);
    if (!t) return;
    const tc_value *fb = J(root, "strings_fallback");
    for (size_t i = 0; i < tc_count(fb); i++) {
        const tc_value *r = tc_array_get(fb, i);
        char *k = tc_string_dup_utf8(tc_array_get(r, 0)), *d = tc_string_dup_utf8(tc_array_get(r, 1)),
             *x = tc_string_dup_utf8(tc_array_get(r, 2));
        char *got = ta_strings_lookup(t, k, d);
        CHECK(strcmp(got, x) == 0, "lookup %s -> '%s' want '%s'", k, got, x);
        free(k); free(d); free(x); free(got);
    }
    const tc_value *pl = J(root, "plurals");
    int bad = 0;
    for (size_t i = 0; i < tc_count(pl); i++) {
        const tc_value *v = tc_array_get(pl, i);
        char key[64], lang[16], status[32], exp[128];
        S(v, "key", key, sizeof key);
        S(v, "lang", lang, sizeof lang);
        S(v, "status", status, sizeof status);
        int has_exp = S(v, "expect", exp, sizeof exp) != NULL;
        unsupported_calls = 0;
        last_unsupported[0] = 0;
        char *got = ta_strings_plural(t, key, lang, I(v, "n"), &e);
        int ok = strcmp(status_name(e), status) == 0;
        if (ok && e == TA_OK) ok = strcmp(got, exp) == 0;
        if (ok && e == TA_ERR_UNSUPPORTED) ok = has_exp && unsupported_calls == 1 && strcmp(last_unsupported, exp) == 0;
        if (!ok) { bad++; printf("  plural %s %s %lld -> %s '%s'\n", key, lang, I(v, "n"), status_name(e), got ? got : last_unsupported); }
        free(got);
    }
    CHECK(bad == 0, "plural vectors: %d mismatched", bad);
    printf("plural vectors: %zu, mismatches %d\n", tc_count(pl), bad);
    ta_strings_free(t);

    const tc_value *cats = J(root, "categories");
    bad = 0;
    for (size_t i = 0; i < tc_count(cats); i++) {
        const tc_value *v = tc_array_get(cats, i);
        char lang[16], cat[16];
        S(v, "lang", lang, sizeof lang);
        S(v, "category", cat, sizeof cat);
        const char *got = ta_plural_category(lang, I(v, "n"));
        if (!got || strcmp(got, cat) != 0) { bad++; printf("  category %s %lld -> %s\n", lang, I(v, "n"), got ? got : "null"); }
    }
    CHECK(bad == 0, "category vectors: %d mismatched", bad);
    printf("CLDR category vectors: %zu, mismatches %d\n", tc_count(cats), bad);
}

int main(int argc, char **argv) {
    if (argc != 2) { fprintf(stderr, "usage: test DIR\n"); return 2; }
    snprintf(dir, sizeof dir, "%s", argv[1]);
    ta_set_unsupported_hook(hook);
    size_t n;
    uint8_t *p = slurp("vectors.json", &n);
    tc_error err;
    tc_value *root = tc_json_read(p, n, 0, &err);
    free(p);
    if (!root) { printf("FAIL vectors.json: %s\n", err.message); return 2; }
    test_catalog(root);
    test_strings(root);
    tc_release(root);
    printf(failures ? "U12 host: FAIL (%d)\n" : "U12 host: PASS\n", failures);
    return failures != 0;
}
