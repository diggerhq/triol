/* tc_tool: command-line driver used by tests/oracle.py and check.sh.
 *
 *   tc_tool plist OUT      read a property list (any supported format) on stdin
 *   tc_tool json OUT       read JSON on stdin (jsonf: fragments allowed)
 *   tc_tool demo OUT       keyed archive of the demo object graph
 *   tc_tool unarchive      secure-decode a keyed archive on stdin, print graph
 *   tc_tool unarchive-insecure   same without secure coding
 *   tc_tool rearchive OUT  decode (secure) then archive again
 *
 * OUT: bin | bin-typed | bin-identity | xml | json | json-pretty |
 *      json-sorted | json-pretty-sorted | json-noslash | json-fragments
 * Errors print "error <code>: <message>" on stderr and exit 1.
 */
#include "../include/tcoding.h"
#include "stub_graph.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint8_t *read_all(FILE *f, size_t *n) {
    size_t cap = 4096, k = 0, r;
    uint8_t *p = malloc(cap);
    while (p && (r = fread(p + k, 1, cap - k, f)) > 0) {
        k += r;
        if (k == cap) p = realloc(p, cap *= 2);
    }
    *n = k;
    return p;
}

static int die(const tc_error *e) {
    fprintf(stderr, "error %d: %s\n", e->code, e->message);
    return 1;
}

static int emit(const tc_value *v, const char *out) {
    tc_buf b = {0};
    tc_error e = {0, ""};
    int r;
    if (!strcmp(out, "bin")) r = tc_bplist_write(v, TC_UNIQUE_CFEQUAL, &b, &e);
    else if (!strcmp(out, "bin-typed")) r = tc_bplist_write(v, TC_UNIQUE_TYPED, &b, &e);
    else if (!strcmp(out, "bin-identity")) r = tc_bplist_write(v, TC_UNIQUE_IDENTITY, &b, &e);
    else if (!strcmp(out, "xml")) r = tc_xmlplist_write(v, &b, &e);
    else if (!strncmp(out, "json", 4)) {
        unsigned o = 0;
        if (strstr(out, "pretty")) o |= TC_JSON_WRITE_PRETTY;
        if (strstr(out, "sorted")) o |= TC_JSON_WRITE_SORTED_KEYS;
        if (strstr(out, "noslash")) o |= TC_JSON_WRITE_NO_ESCAPE_SLASHES;
        if (strstr(out, "fragments")) o |= TC_JSON_WRITE_FRAGMENTS;
        r = tc_json_write(v, o, &b, &e);
    } else {
        fprintf(stderr, "unknown output %s\n", out);
        return 2;
    }
    if (r) return die(&e);
    fwrite(b.p, 1, b.n, stdout);
    tc_buf_free(&b);
    return 0;
}

static sobj *demo_graph(void) {
    sobj *alice = s_person("Alice", 30), *bob = s_person("Bob \xc3\xa9\xf0\x9f\x98\x80", -41);
    alice->friend_ = bob;
    bob->friend_ = alice; /* cycle */
    alice->score = 0.1;
    alice->ratio = 1.5f;
    alice->flag = 1;
    memcpy(alice->blob, "\x00\x01\xfe\xff", 4);
    alice->blob_n = 4;
    sobj *k[] = {s_str("k"), s_str("n")}, *v[] = {s_mstr("mutable"), s_null()};
    sobj *shared = s_str("shared");
    sobj *items[] = {shared, s_num_int(3), s_num_real(2.5), s_num_bool(1), s_date(0), s_dict(2, k, v),
                     s_data("xy", 2), shared, s_num_int(4294967296LL)};
    alice->tags = s_array(&SMutableArray, 9, items);
    return alice;
}

static const tc_class *const root_allowed[] = {&SPerson, &SArray, &SDictionary, &SString, &SNumber, &SDate,
                                               &SNull, &SData};

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: tc_tool plist|json|jsonf|demo|unarchive|unarchive-insecure|rearchive [OUT]\n");
        return 2;
    }
    const char *cmd = argv[1], *out = argc > 2 ? argv[2] : "bin";
    tc_error e = {0, ""};
    int rc = 0;
    if (!strcmp(cmd, "demo")) {
        tc_coder *c = tc_archiver_new(&stub_runtime, 1);
        tc_encode_object(c, "root", demo_graph());
        tc_value *pl = NULL;
        if (tc_archiver_finish(c, TC_FORMAT_BINARY, NULL, &e)) rc = die(&e);
        else {
            pl = tc_archiver_plist(c);
            rc = emit(pl, out);
        }
        tc_release(pl);
        tc_coder_free(c);
        stub_reset();
        return rc;
    }
    size_t n;
    uint8_t *in = read_all(stdin, &n);
    if (!strcmp(cmd, "plist") || !strcmp(cmd, "json") || !strcmp(cmd, "jsonf")) {
        tc_value *v = cmd[0] == 'p' ? tc_plist_read(in, n, NULL, &e)
                                    : tc_json_read(in, n, cmd[4] == 'f' ? TC_JSON_READ_FRAGMENTS : 0, &e);
        rc = v ? emit(v, out) : die(&e);
        tc_release(v);
    } else if (!strncmp(cmd, "unarchive", 9) || !strcmp(cmd, "rearchive")) {
        int secure = strcmp(cmd, "unarchive-insecure") != 0;
        sobj *o = tc_unarchive_root(&stub_runtime, in, n, secure, secure ? root_allowed : NULL,
                                    secure ? sizeof root_allowed / sizeof *root_allowed : 0, &e);
        if (e.code) rc = die(&e);
        else if (cmd[0] == 'u') {
            char *d = s_describe(o);
            printf("%s\n", d);
            free(d);
        } else {
            tc_coder *c = tc_archiver_new(&stub_runtime, 1);
            tc_encode_object(c, "root", o);
            tc_value *pl = NULL;
            if (tc_archiver_finish(c, TC_FORMAT_BINARY, NULL, &e)) rc = die(&e);
            else {
                pl = tc_archiver_plist(c);
                rc = emit(pl, out);
            }
            tc_release(pl);
            tc_coder_free(c);
        }
        stub_reset();
    } else {
        fprintf(stderr, "unknown command %s\n", cmd);
        rc = 2;
    }
    free(in);
    return rc;
}
