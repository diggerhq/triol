/* Unit tests: hand-derived golden bytes, positive cases and negative controls.
 * Every golden below was computed by hand from the format rules documented in
 * README.md, not by running this implementation. Output: one line per check,
 * "PASS name" / "FAIL name", then a summary; exit status 1 on any failure. */
#include "../include/tcoding.h"
#include "stub_graph.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int fails, passes;

static void check(int ok, const char *name) {
    printf("%s %s\n", ok ? "PASS" : "FAIL", name);
    if (ok) passes++;
    else fails++;
}

static int hexval(char c) { return c <= '9' ? c - '0' : (c | 32) - 'a' + 10; }

/* Compares a buffer with a hex string (spaces ignored). */
static int hex_eq(const tc_buf *b, const char *hex) {
    size_t k = 0;
    for (const char *p = hex; *p;) {
        if (*p == ' ') { p++; continue; }
        if (k >= b->n || b->p[k] != (uint8_t)(hexval(p[0]) << 4 | hexval(p[1]))) {
            fprintf(stderr, "  mismatch at byte %zu\n  got: ", k);
            for (size_t i = 0; i < b->n; i++) fprintf(stderr, "%02x", b->p[i]);
            fprintf(stderr, "\n");
            return 0;
        }
        k++;
        p += 2;
    }
    if (k != b->n) fprintf(stderr, "  length %zu, expected %zu\n", b->n, k);
    return k == b->n;
}

static uint8_t *unhex(const char *hex, size_t *n) {
    uint8_t *o = malloc(strlen(hex) / 2 + 1);
    size_t k = 0;
    for (const char *p = hex; *p;) {
        if (*p == ' ') { p++; continue; }
        o[k++] = (uint8_t)(hexval(p[0]) << 4 | hexval(p[1]));
        p += 2;
    }
    *n = k;
    return o;
}

static int bin_is(const tc_value *v, tc_unique_policy pol, const char *hex) {
    tc_buf b = {0};
    tc_error e = {0, ""};
    int ok = tc_bplist_write(v, pol, &b, &e) == 0 && hex_eq(&b, hex);
    tc_buf_free(&b);
    return ok;
}

static int text_is(int json, const tc_value *v, unsigned opts, const char *want) {
    tc_buf b = {0};
    tc_error e = {0, ""};
    int r = json ? tc_json_write(v, opts, &b, &e) : tc_xmlplist_write(v, &b, &e);
    int ok = r == 0 && b.n == strlen(want) && !memcmp(b.p, want, b.n);
    if (!ok) fprintf(stderr, "  got (%d): %.*s\n", r, (int)b.n, b.p ? (char *)b.p : "");
    tc_buf_free(&b);
    return ok;
}

static int read_fails(const char *hex, int code) {
    size_t n;
    uint8_t *p = unhex(hex, &n);
    tc_error e = {0, ""};
    tc_value *v = tc_bplist_read(p, n, &e);
    free(p);
    tc_release(v);
    return !v && e.code == code;
}

static const char *TRAILER1 = "000000000000 01 01"; /* unused x6 (incl. sort version), offsize, refsize */

static char *bp(const char *body, const char *table, int nobj, int tableoff) {
    static char out[2048];
    snprintf(out, sizeof out, "62706c6973743030 %s %s %s %016x %016x %016x", body, table, TRAILER1, nobj, 0,
             tableoff);
    return out;
}

static char last_unsupported[64];
static void hook(const char *what) { snprintf(last_unsupported, sizeof last_unsupported, "%s", what); }

static void test_bplist(void) {
    tc_value *d = tc_dict(), *one = tc_int(1), *a = tc_array();
    tc_dict_set_cstr(d, "a", one);
    check(bin_is(d, TC_UNIQUE_CFEQUAL, bp("d10102 5161 1001", "080b0d", 3, 15)), "bplist golden {a:1}");

    /* Booleans are never merged: the repeated kCFBooleanTrue gets a dead slot. */
    tc_array_append(a, tc_bool(1));
    tc_array_append(a, tc_bool(1));
    check(bin_is(a, TC_UNIQUE_CFEQUAL, bp("a20101 09 09", "080b0c", 3, 13)), "bplist golden [true,true] dead slot");
    tc_release(a);

    /* CFEqual merges 1 and 1.0; the typed policy keeps them apart. */
    a = tc_array();
    tc_value *r1 = tc_real(1.0);
    tc_array_append(a, one);
    tc_array_append(a, r1);
    check(bin_is(a, TC_UNIQUE_CFEQUAL, bp("a20101 1001", "080b", 2, 13)), "bplist CFEqual merges 1 and 1.0");
    check(bin_is(a, TC_UNIQUE_TYPED, bp("a20102 1001 233ff0000000000000", "080b0d", 3, 22)),
          "bplist typed keeps 1 and 1.0 apart");
    tc_release(a);
    tc_release(r1);

    /* Integer widths. */
    struct { int64_t hi; uint64_t lo; const char *obj; } iv[] = {
        {0, 255, "10ff"},
        {0, 256, "110100"},
        {0, 65536, "1200010000"},
        {0, 4294967296ULL, "130000000100000000"},
        {-1, (uint64_t)-1, "13ffffffffffffffff"},
        {0, UINT64_MAX, "1400000000000000 00ffffffffffffffff"},
    };
    for (size_t i = 0; i < sizeof iv / sizeof *iv; i++) {
        tc_value *v = tc_int128(iv[i].hi, iv[i].lo);
        char name[64];
        snprintf(name, sizeof name, "bplist int width #%zu", i);
        check(bin_is(v, TC_UNIQUE_CFEQUAL, bp(iv[i].obj, "08", 1, 8 + (int)strlen(iv[i].obj) / 2)), name);
        tc_release(v);
    }

    /* float32, string forms, long count, UID. */
    tc_value *f = tc_real32(1.5f);
    check(bin_is(f, TC_UNIQUE_CFEQUAL, bp("223fc00000", "08", 1, 13)), "bplist float32 as 0x22");
    tc_release(f);
    tc_value *s = tc_string_cstr("\xc3\xa9");
    check(bin_is(s, TC_UNIQUE_CFEQUAL, bp("6100e9", "08", 1, 11)), "bplist non-ASCII string as UTF-16BE");
    tc_release(s);
    s = tc_string_cstr("abcdefghijklmno");
    check(bin_is(s, TC_UNIQUE_CFEQUAL, bp("5f100f 6162636465666768696a6b6c6d6e6f", "08", 1, 26)),
          "bplist count 15 uses extended length");
    tc_release(s);
    tc_value *u = tc_uid(300);
    check(bin_is(u, TC_UNIQUE_CFEQUAL, bp("81012c", "08", 1, 11)), "bplist UID 300 as 0x81");
    tc_release(u);
    tc_value *dt = tc_date(0);
    check(bin_is(dt, TC_UNIQUE_CFEQUAL, bp("330000000000000000", "08", 1, 17)), "bplist date");
    tc_release(dt);

    /* Round trip preserves pointer sharing per object ref (same ref -> same value). */
    tc_buf b = {0};
    tc_error e = {0, ""};
    tc_bplist_write(d, TC_UNIQUE_CFEQUAL, &b, &e);
    tc_value *back = tc_bplist_read(b.p, b.n, &e);
    check(back && tc_equal(back, d), "bplist read back {a:1}");
    tc_release(back);
    tc_buf_free(&b);

    /* Negative controls: the reader refuses corrupt input. */
    check(read_fails("62706c697374303000", TC_ERR_PLIST_READ_CORRUPT), "bplist reject truncated");
    check(read_fails(bp("a10101", "08", 1, 11), TC_ERR_PLIST_READ_CORRUPT), "bplist reject ref out of range");
    check(read_fails(bp("a10100", "08", 1, 11), TC_ERR_PLIST_READ_CORRUPT), "bplist reject self-containing array");
    check(read_fails(bp("1001", "07", 1, 10), TC_ERR_PLIST_READ_CORRUPT), "bplist reject offset inside header");
    check(read_fails("62706c6973743030 1001 08 000000000000 01 00 0000000000000001 0000000000000000 000000000000000a",
                     TC_ERR_PLIST_READ_CORRUPT), "bplist reject refsize 0");
    check(read_fails(bp("d10101 1001", "080b", 2, 13), TC_ERR_PLIST_READ_CORRUPT), "bplist reject non-string key");
    check(read_fails(bp("51ff", "08", 1, 10), TC_ERR_PLIST_READ_CORRUPT), "bplist reject non-ASCII in 0x5_ string");
    last_unsupported[0] = 0;
    check(read_fails(bp("c0", "08", 1, 9), TC_ERR_PLIST_READ_CORRUPT) && !strcmp(last_unsupported, "bplist_set"),
          "bplist set object reports UNSUPPORTED bplist_set");

    tc_release(one);
    tc_release(d);
}

static void test_xml(void) {
    tc_value *d = tc_dict(), *a = tc_array(), *i = tc_int(1), *r = tc_real(2.5), *s = tc_string_cstr("x<&>"),
             *dt = tc_date(0), *da = tc_data("hello", 5), *e = tc_dict();
    tc_array_append(a, i);
    tc_array_append(a, r);
    tc_array_append(a, s);
    tc_dict_set_cstr(d, "b", tc_bool(1)); /* inserted out of order: XML sorts keys */
    tc_dict_set_cstr(d, "a", a);
    tc_dict_set_cstr(d, "f", e);
    tc_dict_set_cstr(d, "e", da);
    tc_dict_set_cstr(d, "d", dt);
    const char *want =
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n"
        "<plist version=\"1.0\">\n"
        "<dict>\n"
        "\t<key>a</key>\n\t<array>\n\t\t<integer>1</integer>\n\t\t<real>2.5</real>\n\t\t<string>x&lt;&amp;&gt;</string>\n\t</array>\n"
        "\t<key>b</key>\n\t<true/>\n"
        "\t<key>d</key>\n\t<date>2001-01-01T00:00:00Z</date>\n"
        "\t<key>e</key>\n\t<data>\n\taGVsbG8=\n\t</data>\n"
        "\t<key>f</key>\n\t<dict/>\n"
        "</dict>\n"
        "</plist>\n";
    check(text_is(0, d, 0, want), "xml golden mixed dict");
    tc_error err = {0, ""};
    tc_value *back = tc_xmlplist_read((const uint8_t *)want, strlen(want), &err);
    check(back && tc_equal(back, d), "xml read back golden");
    tc_release(back);

    tc_value *nan = tc_real(NAN);
    check(text_is(0, nan, 0, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<real>nan</real>\n</plist>\n"),
          "xml real nan spelling");
    tc_release(nan);

    const char *bad[] = {
        "<plist><dict><key>a</key></dict></plist>",           /* key without value */
        "<plist><integer>12x</integer></plist>",              /* bad integer */
        "<plist><array><string>a</array></plist>",            /* mismatched tags */
        "<plist><date>2001-01-01</date></plist>",             /* partial date */
        "<plist><string>a &bogus; b</string></plist>",        /* unknown entity */
    };
    for (size_t k = 0; k < sizeof bad / sizeof *bad; k++) {
        char name[64];
        snprintf(name, sizeof name, "xml reject malformed #%zu", k);
        tc_value *v = tc_xmlplist_read((const uint8_t *)bad[k], strlen(bad[k]), &err);
        check(!v && err.code == TC_ERR_PLIST_READ_CORRUPT, name);
        tc_release(v);
    }
    const char *uidxml = "<plist><dict><key>CF$UID</key><integer>7</integer></dict></plist>";
    tc_value *uidx = tc_xmlplist_read((const uint8_t *)uidxml, strlen(uidxml), &err);
    check(uidx && tc_type_of(uidx) == TC_UID && tc_uid_value(uidx) == 7, "xml CF$UID dict reads as UID");
    tc_release(uidx);

    last_unsupported[0] = 0;
    tc_buf b = {0};
    check(tc_plist_write(d, TC_FORMAT_OPENSTEP, &b, &err) == TC_ERR_UNSUPPORTED &&
          !strcmp(last_unsupported, "plist_write_openstep"), "openstep write reports UNSUPPORTED");
    tc_buf_free(&b);

    tc_release(i); tc_release(r); tc_release(s); tc_release(dt); tc_release(da); tc_release(e);
    tc_release(a); tc_release(d);
}

static tc_value *json(const char *s, unsigned opts, tc_error *e) {
    return tc_json_read((const uint8_t *)s, strlen(s), opts, e);
}

static void test_json(void) {
    tc_error e = {0, ""};
    tc_value *v = json("{\"b\":[1,2.5,\"a/b\"],\"a\":null}", 0, &e);
    check(v != NULL, "json read object");
    check(v && text_is(1, v, 0, "{\"b\":[1,2.5,\"a\\/b\"],\"a\":null}"), "json golden compact (insertion order, \\/)");
    check(v && text_is(1, v, TC_JSON_WRITE_PRETTY | TC_JSON_WRITE_SORTED_KEYS,
                       "{\n  \"a\" : null,\n  \"b\" : [\n    1,\n    2.5,\n    \"a\\/b\"\n  ]\n}"),
          "json golden pretty sorted");
    check(v && text_is(1, v, TC_JSON_WRITE_NO_ESCAPE_SLASHES, "{\"b\":[1,2.5,\"a/b\"],\"a\":null}"),
          "json withoutEscapingSlashes");
    tc_release(v);

    v = json("{\"k10\":1,\"K2\":2,\"k1\":3}", 0, &e);
    check(v && text_is(1, v, TC_JSON_WRITE_SORTED_KEYS, "{\"k1\":3,\"K2\":2,\"k10\":1}"),
          "json sorted keys numeric + case-insensitive");
    tc_release(v);

    v = json("[[],{}]", 0, &e);
    check(v && text_is(1, v, TC_JSON_WRITE_PRETTY, "[\n  [\n\n  ],\n  {\n\n  }\n]"), "json pretty empty containers");
    tc_release(v);

    v = json("[0.1,1e20,1e-7,100.0,-0.0,123456789012345678,\"\\u0001\\t\\ud83d\\ude00\"]", 0, &e);
    check(v && text_is(1, v, 0, "[0.1,1e+20,1e-07,100,-0,123456789012345678,\"\\u0001\\t\xf0\x9f\x98\x80\"]"),
          "json golden numbers and escapes");
    tc_release(v);

    /* UTF-16LE input without BOM is detected. */
    const uint8_t u16[] = {'[', 0, '1', 0, ']', 0};
    v = tc_json_read(u16, sizeof u16, 0, &e);
    check(v && tc_count(v) == 1 && tc_int_value(tc_array_get(v, 0)) == 1, "json UTF-16LE detection");
    tc_release(v);

    v = json("1", 0, &e);
    check(!v && e.code == TC_ERR_PLIST_READ_CORRUPT, "json fragment refused without option");
    v = json("1", TC_JSON_READ_FRAGMENTS, &e);
    check(v && tc_int_value(v) == 1, "json fragment allowed with option");
    tc_release(v);

    const char *bad[] = {"[1,]", "[01]", "[\"\\ud800\"]", "{\"a\" 1}", "[1] x", "[\"a\nb\"]", "[tru]", "", "[1e]",
                         "{1:2}"};
    for (size_t k = 0; k < sizeof bad / sizeof *bad; k++) {
        char name[64];
        snprintf(name, sizeof name, "json reject malformed #%zu", k);
        v = json(bad[k], 0, &e);
        check(!v && e.code == TC_ERR_PLIST_READ_CORRUPT, name);
        tc_release(v);
    }

    /* Writer refuses what NSJSONSerialization refuses. */
    tc_buf b = {0};
    tc_value *a = tc_array(), *n = tc_real(INFINITY), *dt = tc_date(1);
    tc_array_append(a, n);
    check(tc_json_write(a, 0, &b, &e) == TC_ERR_PLIST_WRITE_INVALID && b.n == 0, "json reject infinity");
    tc_release(a);
    a = tc_array();
    tc_array_append(a, dt);
    check(tc_json_write(a, 0, &b, &e) == TC_ERR_PLIST_WRITE_INVALID && !tc_json_is_valid(a), "json reject NSDate");
    check(tc_json_write(n, 0, &b, &e) == TC_ERR_PLIST_WRITE_INVALID, "json reject non-container top level");
    tc_release(a); tc_release(n); tc_release(dt);
    tc_buf_free(&b);

    last_unsupported[0] = 0;
    v = json("{a:1}", TC_JSON_READ_JSON5, &e);
    check(!v && e.code == TC_ERR_UNSUPPORTED && !strcmp(last_unsupported, "json5"), "json5 reports UNSUPPORTED");
}

static const tc_class *const allowed[] = {&SPerson, &SArray, &SDictionary, &SString, &SNumber, &SDate, &SNull,
                                          &SData};
#define NALLOWED (sizeof allowed / sizeof *allowed)

static int archive(void *root, int secure, tc_buf *b, tc_error *e) {
    b->n = 0;
    return tc_archive_root(&stub_runtime, root, secure, TC_FORMAT_BINARY, b, e);
}

static void test_keyed(void) {
    tc_buf b = {0};
    tc_error e = {0, ""};

    /* Golden: archivedDataWithRootObject:@"hi" (hand-derived). */
    check(archive(s_str("hi"), 1, &b, &e) == 0 &&
          hex_eq(&b, "62706c6973743030 d4 01 02 03 04 05 06 07 0a"
                     " 58 2476657273696f6e 59 2461726368697665 72 54 24746f70 58 246f626a65637473"
                     " 12 000186a0 5f100f 4e534b657965644172636869766572"
                     " d1 08 09 54 726f6f74 80 01 a2 0b 0c 55 246e756c6c 52 6869"
                     " 08 11 1a 24 29 32 37 49 4c 51 53 56 5c"
                     " 000000000000 01 01 000000000000000d 0000000000000000 000000000000005f"),
          "keyed golden archive of NSString root");

    /* Positive: secure round trip of a graph with a cycle and shared objects. */
    sobj *alice = s_person("Alice", 30), *bob = s_person("Bob", 41);
    alice->friend_ = bob;
    bob->friend_ = alice;
    sobj *shared = s_str("s");
    sobj *items[] = {shared, s_num_int(1), shared, s_date(12.5), s_null()};
    alice->tags = s_array(&SArray, 5, items);
    check(archive(alice, 1, &b, &e) == 0, "keyed secure archive of cyclic graph");
    sobj *back = tc_unarchive_root(&stub_runtime, b.p, b.n, 1, allowed, NALLOWED, &e);
    check(back && back->friend_ && back->friend_->friend_ == back, "keyed decode restores cycle identity");
    check(back && back->tags && back->tags->n == 5 && back->tags->items[0] == back->tags->items[2],
          "keyed decode restores shared object identity");
    char *d1 = s_describe(alice), *d2 = back ? s_describe(back) : NULL;
    check(d2 && !strcmp(d1, d2), "keyed decode equals original graph");
    free(d1);
    free(d2);

    /* Negative: unexpected class refused under secure coding (Gadget where only Person allowed). */
    alice->gadget = s_gadget();
    check(archive(alice, 1, &b, &e) == 0, "keyed archive with gadget");
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 1, allowed, NALLOWED, &e);
    check(!back && e.code == TC_ERR_CODER_READ_CORRUPT && strstr(e.message, "unexpected class 'Gadget'"),
          "keyed secure decode refuses unexpected class");
    /* Control for the control: the same bytes decode without secure coding. */
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 0, NULL, 0, &e);
    check(back && back->gadget && back->gadget->cls == &SGadget, "keyed insecure decode accepts the same archive");
    alice->gadget = NULL;

    /* Negative: root class not in the allowed list. */
    const tc_class *const only_array[] = {&SArray};
    check(archive(alice, 1, &b, &e) == 0, "keyed archive for allow-list test");
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 1, only_array, 1, &e);
    check(!back && e.code == TC_ERR_CODER_READ_CORRUPT && strstr(e.message, "unexpected class 'Person'"),
          "keyed secure decode refuses root outside allow-list");

    /* Negative: class that does not adopt NSSecureCoding. */
    check(archive(s_legacy(), 1, &b, &e) == TC_ERR_CODER_INVALID_VALUE, "keyed secure archive refuses non-secure class");
    check(archive(s_legacy(), 0, &b, &e) == 0, "keyed insecure archive of non-secure class");
    const tc_class *const legacy[] = {&SLegacy};
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 1, legacy, 1, &e);
    check(!back && e.code == TC_ERR_CODER_READ_CORRUPT && strstr(e.message, "does not adopt"),
          "keyed secure decode refuses non-secure class");
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 0, NULL, 0, &e);
    check(back && back->cls == &SLegacy && back->age == 9000, "keyed insecure decode of non-secure class");

    /* Negative: corrupt archives. */
    tc_value *pl = tc_dict(), *objs = tc_array(), *top = tc_dict(), *ver = tc_int(100000),
             *arch = tc_string_cstr("NSKeyedArchiver"), *null = tc_string_cstr("$null"), *u = tc_uid(5),
             *bad = tc_string_cstr("NSKeyedArchiverX");
    tc_array_append(objs, null);
    tc_dict_set_cstr(top, "root", u);
    tc_dict_set_cstr(pl, "$version", ver);
    tc_dict_set_cstr(pl, "$archiver", arch);
    tc_dict_set_cstr(pl, "$top", top);
    tc_dict_set_cstr(pl, "$objects", objs);
    tc_buf pb = {0};
    tc_bplist_write(pl, TC_UNIQUE_CFEQUAL, &pb, &e);
    back = tc_unarchive_root(&stub_runtime, pb.p, pb.n, 1, allowed, NALLOWED, &e);
    check(!back && e.code == TC_ERR_CODER_READ_CORRUPT, "keyed reject UID out of range");
    tc_dict_set_cstr(pl, "$archiver", bad);
    pb.n = 0;
    tc_bplist_write(pl, TC_UNIQUE_CFEQUAL, &pb, &e);
    back = tc_unarchive_root(&stub_runtime, pb.p, pb.n, 1, allowed, NALLOWED, &e);
    check(!back && e.code == TC_ERR_PLIST_READ_CORRUPT, "keyed reject unknown $archiver");
    tc_buf_free(&pb);
    tc_release(pl); tc_release(objs); tc_release(top); tc_release(ver); tc_release(arch); tc_release(null);
    tc_release(u); tc_release(bad);

    /* Unknown class name in the archive. */
    check(archive(alice, 1, &b, &e) == 0, "keyed archive for class-name test");
    char *p = NULL;
    for (size_t k = 0; !p && k + 6 <= b.n; k++)
        if (!memcmp(b.p + k, "Person", 6)) p = (char *)b.p + k;
    if (p) memcpy(p, "Persoo", 6);
    back = tc_unarchive_root(&stub_runtime, b.p, b.n, 1, allowed, NALLOWED, &e);
    check(p && !back && e.code == TC_ERR_CODER_READ_CORRUPT && strstr(e.message, "cannot decode object of class (Persoo)"),
          "keyed reject unknown class name");

    /* Conditional objects: omitted unless encoded unconditionally elsewhere. */
    tc_coder *c = tc_archiver_new(&stub_runtime, 1);
    sobj *x = s_str("x");
    tc_encode_conditional_object(c, "cond", x);
    tc_encode_object(c, "y", s_str("y"));
    tc_archiver_finish(c, TC_FORMAT_BINARY, NULL, &e);
    tc_value *res = tc_archiver_plist(c);
    tc_value *t = tc_dict_get_cstr(res, "$top");
    check(t && !tc_dict_get_cstr(t, "cond") && tc_dict_get_cstr(t, "y"), "keyed conditional object omitted");
    tc_release(res);
    tc_coder_free(c);

    last_unsupported[0] = 0;
    c = tc_archiver_new(&stub_runtime, 0);
    int iv = 3;
    check(tc_encode_value_of_objc_type(c, "i", &iv) == TC_ERR_UNSUPPORTED &&
          !strcmp(last_unsupported, "nscoder_objc_type") && tc_coder_error(c) != NULL,
          "encodeValueOfObjCType reports UNSUPPORTED");
    tc_coder_free(c);

    tc_buf_free(&b);
    stub_reset();
}

int main(void) {
    tc_set_unsupported_hook(hook);
    test_bplist();
    test_xml();
    test_json();
    test_keyed();
    printf("%d passed, %d failed\n", passes, fails);
    return fails ? 1 : 0;
}
