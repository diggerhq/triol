/* N08 host tests: NSTask/NSPipe, wire v0, secure coding, NSXPCConnection and
 * NSDistributedNotificationCenter on the test stubs. Original, Apache-2.0.
 *
 *   test_ipc CHILD [group]   groups: positive, task, coder, vectors, xpc, negative, dnc, all
 * `positive` prints the transcript graded against tests/expected/positive.txt, the
 * same lines tests/probe.m prints on a Mac. `vectors` prints "vector NAME HEX" lines
 * graded against tests/vectors.json. Every other group prints "ok"/"FAIL" lines.
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "stub.h"
#include "tfi.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static const char *child_path;
static int failures, checks;

#define CHECK(cond, ...)                                                   \
    do {                                                                   \
        checks++;                                                          \
        if (!(cond)) {                                                     \
            failures++;                                                    \
            printf("FAIL %s:%d: ", __FILE__, __LINE__);                    \
            printf(__VA_ARGS__);                                           \
            printf("\n");                                                  \
        }                                                                  \
    } while (0)

/* ---- helpers ------------------------------------------------------------------ */

/* Launch child with args; stdout (and optionally stdin) piped. Returns output. */
static char *run_child(const char *const *args, size_t n, const char *input, int *status, int *reason) {
    tfi_task *t = tfi_task_create();
    tfi_pipe *out = tfi_pipe_create(), *in = input ? tfi_pipe_create() : NULL;
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, args, n);
    tfi_task_set_stdio(t, 1, out, NULL);
    if (in) tfi_task_set_stdio(t, 0, in, NULL);
    if (tfi_task_launch(t) != TFI_OK) {
        printf("FAIL launch: %s\n", tfi_last_reason());
        failures++;
        return strdup("");
    }
    if (in) {
        tfi_fh_write(tfi_pipe_writer(in), input, strlen(input));
        tfi_fh_close(tfi_pipe_writer(in));
    }
    tfi_data d;
    tfi_fh_read_to_end(tfi_pipe_reader(out), &d);
    tfi_task_wait(t);
    tfi_task_status(t, status, reason);
    tfi_pipe_release(out);
    tfi_pipe_release(in);
    tfi_task_release(t);
    return (char *)d.bytes;
}

/* ---- the XPC service used by every XPC test -------------------------------------- */

#define SERVICE "com.tirol.n08.upper"

static tfi_interface *make_interface(void) {
    tfi_interface *i = tfi_interface_create("N08UpperProtocol");
    tfi_arg_decl str = {'@', "NSString"}, q = {'q', NULL}, arr = {'@', "NSArray"}, wid = {'@', "Widget"};
    tfi_interface_add_method(i, "upperString:withReply:", 1, &str, true, 1, &str);
    tfi_arg_decl two[2] = {q, q};
    tfi_interface_add_method(i, "sum:and:withReply:", 2, two, true, 1, &q);
    tfi_interface_add_method(i, "makeWidget:withReply:", 1, &str, true, 1, &wid);
    tfi_interface_add_method(i, "words:withReply:", 1, &str, true, 1, &arr);
    tfi_interface_add_method(i, "secretFor:withReply:", 1, &str, true, 1, &str);
    tfi_interface_add_method(i, "count:withReply:", 1, &arr, true, 1, &q);
    tfi_interface_add_method(i, "ping", 0, NULL, false, 0, NULL);
    tfi_interface_add_method(i, "crash", 0, NULL, false, 0, NULL);
    return i;
}

static void register_classes(void) {
    tfi_class_reset();
    tfi_class_desc w = {.name = "Widget", .supports_secure_coding = true, .nfields = 2,
                        .field_keys = {"name", "size"}};
    w.field_classes[0] = tfi_classes_of("NSString", NULL);
    w.field_classes[1] = tfi_classes_of("NSNumber", NULL);
    tfi_class_register(&w);
    tfi_class_desc big = {.name = "BigWidget", .superclass = "Widget", .supports_secure_coding = true};
    tfi_class_register(&big);
    tfi_class_desc secret = {.name = "Secret", .supports_secure_coding = true, .nfields = 1,
                             .field_keys = {"payload"}};
    secret.field_classes[0] = tfi_classes_of("NSData", NULL);
    tfi_class_register(&secret);
    tfi_class_desc legacy = {.name = "Legacy", .supports_secure_coding = false};
    tfi_class_register(&legacy);
}

static atomic_int pings;
static tfi_conn *server_conns[8];
static atomic_int nserver;

static tfi_val *widget(const char *name, int64_t size) {
    const char *keys[2] = {"name", "size"};
    tfi_val *vals[2] = {tfi_string(name), tfi_number_int(size)};
    return tfi_object("Widget", 2, keys, vals);
}

static void service_impl(void *self, const char *sel, tfi_val *const *args, size_t n, tfi_reply *r) {
    (void)self;
    (void)n;
    if (!strcmp(sel, "upperString:withReply:")) {
        char *s = strdup(args[0] && args[0]->kind == TFI_V_STRING ? args[0]->u.str.s : "");
        for (char *p = s; *p; p++)
            if (*p >= 'a' && *p <= 'z') *p -= 32;
        tfi_val *v = tfi_string(s);
        free(s);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "sum:and:withReply:")) {
        tfi_val *v = tfi_int(args[0]->u.i + args[1]->u.i);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "makeWidget:withReply:")) {
        tfi_val *v = widget(args[0]->u.str.s, 3);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "words:withReply:")) {
        /* "a b Secret" -> [@"a", @"b", <Secret>]: a word "Secret" smuggles a class. */
        tfi_val *items[8];
        size_t k = 0;
        char *s = strdup(args[0]->u.str.s), *save = NULL;
        for (char *w = strtok_r(s, " ", &save); w && k < 8; w = strtok_r(NULL, " ", &save)) {
            if (!strcmp(w, "Secret")) {
                const char *key = "payload";
                tfi_val *pv = tfi_data_val("k3y", 3);
                items[k++] = tfi_object("Secret", 1, &key, &pv);
            } else {
                items[k++] = tfi_string(w);
            }
        }
        free(s);
        tfi_val *v = tfi_array(k, items);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "secretFor:withReply:")) {
        /* The interface promises an NSString; the service answers with a Secret. */
        const char *key = "payload";
        tfi_val *pv = tfi_data_val("k3y", 3);
        tfi_val *v = !strcmp(args[0]->u.str.s, "legacy") ? tfi_object("Legacy", 0, NULL, NULL)
                                                          : tfi_object("Secret", 1, &key, &pv);
        if (!strcmp(args[0]->u.str.s, "legacy")) tfi_val_free(pv);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "count:withReply:")) {
        tfi_val *v = tfi_int((int64_t)args[0]->u.arr.n);
        tfi_reply_send(r, 1, &v);
    } else if (!strcmp(sel, "ping")) {
        atomic_fetch_add(&pings, 1);
    } else if (!strcmp(sel, "crash")) {
        /* The service process "dies": its side of every connection goes away. */
        int k = atomic_load(&nserver);
        for (int i = 0; i < k; i++)
            if (server_conns[i]) tfi_conn_invalidate(server_conns[i]);
    }
}

static tfi_interface *server_iface;

static bool service_accept(void *ctx, tfi_conn *c) {
    (void)ctx;
    tfi_conn_set_exported(c, server_iface, NULL, service_impl);
    int k = atomic_fetch_add(&nserver, 1);
    if (k < 8) server_conns[k] = tfi_conn_retain(c);
    return true;
}

/* ---- reply capture ---------------------------------------------------------------- */

typedef struct capture {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    int replies, errors;
    long code;
    char text[512];
} capture;

static void cap_init(capture *c) {
    memset(c, 0, sizeof *c);
    pthread_mutex_init(&c->mu, NULL);
    pthread_cond_init(&c->cv, NULL);
}

static void cap_reply(void *ctx, tfi_val *const *v, size_t n) {
    capture *c = ctx;
    pthread_mutex_lock(&c->mu);
    c->replies++;
    c->text[0] = 0;
    for (size_t i = 0; i < n; i++) {
        char *d = tfi_val_describe(v[i]);
        strncat(c->text, d, sizeof c->text - strlen(c->text) - 1);
        free(d);
    }
    pthread_cond_broadcast(&c->cv);
    pthread_mutex_unlock(&c->mu);
}

static void cap_err(void *ctx, tfi_error e) {
    capture *c = ctx;
    pthread_mutex_lock(&c->mu);
    c->errors++;
    c->code = e.code;
    pthread_cond_broadcast(&c->cv);
    pthread_mutex_unlock(&c->mu);
}

static bool cap_wait(capture *c, int events) {
    struct timespec end;
    clock_gettime(CLOCK_REALTIME, &end);
    end.tv_sec += 5;
    pthread_mutex_lock(&c->mu);
    while (c->replies + c->errors < events)
        if (pthread_cond_timedwait(&c->cv, &c->mu, &end) != 0) break;
    bool ok = c->replies + c->errors >= events;
    pthread_mutex_unlock(&c->mu);
    return ok;
}

static tfi_listener *listener;
static tfi_interface *client_iface;

static void xpc_setup(void) {
    register_classes();
    server_iface = make_interface();
    client_iface = make_interface();
    tfi_classes wc = tfi_classes_of("Widget", NULL);
    tfi_interface_set_classes(server_iface, "makeWidget:withReply:", 0, true, &wc);
    tfi_interface_set_classes(client_iface, "makeWidget:withReply:", 0, true, &wc);
    listener = tfi_listener_create(SERVICE, service_accept, NULL);
    tfi_listener_resume(listener);
}

static void xpc_teardown(void) {
    tfi_listener_invalidate(listener);
    int k = atomic_load(&nserver);
    for (int i = 0; i < k && i < 8; i++)
        if (server_conns[i]) {
            tfi_conn_invalidate(server_conns[i]);
            tfi_conn_release(server_conns[i]);
        }
    atomic_store(&nserver, 0);
    memset(server_conns, 0, sizeof server_conns);
    tfi_interface_free(server_iface);
    tfi_interface_free(client_iface);
    server_iface = client_iface = NULL;
}

static tfi_conn *client(void) {
    tfi_conn *c = tfi_conn_create(SERVICE);
    tfi_conn_set_remote_interface(c, client_iface);
    tfi_conn_resume(c);
    return c;
}

/* Call sel with one argument; returns the capture's text or "error NNNN". */
static void call1(tfi_conn *c, const char *sel, tfi_val *arg, bool sync, char *out, size_t len) {
    capture cap;
    cap_init(&cap);
    tfi_status s = tfi_conn_call(c, sel, 1, &arg, cap_reply, cap_err, &cap, sync);
    tfi_val_free(arg);
    if (s != TFI_OK) {
        snprintf(out, len, "raise %s: %s", tfi_exception_name(s), tfi_last_reason());
        return;
    }
    if (!cap_wait(&cap, 1)) snprintf(out, len, "timeout");
    else if (cap.errors) snprintf(out, len, "error %ld", cap.code);
    else snprintf(out, len, "%s", cap.text);
}

/* ---- positive transcript ------------------------------------------------------------ */

static void group_positive(void) {
    /* 1. Run a child and pipe data through it. */
    const char *cat[1] = {"cat"};
    int st = -1, why = -1;
    char *out = run_child(cat, 1, "hello from the parent\n", &st, &why);
    printf("child stdout: %s", out);
    printf("child status: %d reason: %d\n", st, why);
    free(out);
    const char *ex[2] = {"exit", "37"};
    out = run_child(ex, 2, NULL, &st, &why);
    printf("exit child status: %d reason: %d\n", st, why);
    free(out);
    /* 2. Call an XPC service through a proxy. */
    xpc_setup();
    tfi_conn *c = client();
    char buf[512];
    call1(c, "upperString:withReply:", tfi_string("hello xpc"), true, buf, sizeof buf);
    printf("upperString: %s\n", buf);
    tfi_val *two[2] = {tfi_int(40), tfi_int(2)};
    capture cap;
    cap_init(&cap);
    tfi_conn_call(c, "sum:and:withReply:", 2, two, cap_reply, cap_err, &cap, true);
    tfi_val_free(two[0]);
    tfi_val_free(two[1]);
    printf("sum: %s\n", cap.text);
    call1(c, "makeWidget:withReply:", tfi_string("gear"), false, buf, sizeof buf);
    printf("makeWidget: %s\n", buf);
    call1(c, "words:withReply:", tfi_string("alpha beta"), false, buf, sizeof buf);
    printf("words: %s\n", buf);
    tfi_conn_invalidate(c);
    tfi_conn_release(c);
    xpc_teardown();
}

/* ---- NSTask / NSPipe ----------------------------------------------------------- */

static int handler_runs;
static bool handler_saw_done;
static void on_exit_handler(tfi_task *t, void *ctx) {
    (void)ctx;
    handler_runs++;
    int st;
    handler_saw_done = tfi_task_status(t, &st, NULL) == TFI_OK && !tfi_task_is_running(t);
}

static void group_task(void) {
    int st, why;
    char *out;
    const char *args[3] = {"args", "one two", "thr\"ee"};
    out = run_child(args, 3, NULL, &st, &why);
    CHECK(!strcmp(out, "one two\nthr\"ee\n") && st == 0 && why == TFI_TERM_EXIT, "args: %s", out);
    free(out);

    const char *sig[2] = {"signal", "9"};
    out = run_child(sig, 2, NULL, &st, &why);
    CHECK(st == 9 && why == TFI_TERM_UNCAUGHT_SIGNAL, "signal: %d %d", st, why);
    free(out);

    /* environment: replaced, and inherited when not set */
    setenv("N08_INHERITED", "from-parent", 1);
    const char *envarg[2] = {"env", "N08_VAR"};
    tfi_task *t = tfi_task_create();
    tfi_pipe *p = tfi_pipe_create();
    const char *env[1] = {"N08_VAR=set-by-task"};
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, envarg, 2);
    tfi_task_set_environment(t, env, 1);
    tfi_task_set_stdio(t, 1, p, NULL);
    CHECK(tfi_task_launch(t) == TFI_OK, "env launch");
    tfi_data d;
    tfi_fh_read_to_end(tfi_pipe_reader(p), &d);
    CHECK(!strcmp((char *)d.bytes, "set-by-task\n"), "env: %s", d.bytes);
    tfi_data_free(&d);
    tfi_task_wait(t);
    /* setters after launch raise */
    tfi_status s = tfi_task_set_path(t, "/bin/true");
    CHECK(s == TFI_EXC_INVALID_ARGUMENT && !strcmp(tfi_last_reason(), "task already launched"), "set after launch");
    s = tfi_task_launch(t);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT && !strcmp(tfi_last_reason(), "task already launched"), "launch twice");
    tfi_pipe_release(p);
    tfi_task_release(t);

    const char *inh[2] = {"env", "N08_INHERITED"};
    out = run_child(inh, 2, NULL, &st, &why);
    CHECK(!strcmp(out, "from-parent\n"), "inherit env: %s", out);
    free(out);

    /* cwd */
    t = tfi_task_create();
    p = tfi_pipe_create();
    const char *pwd[1] = {"pwd"};
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, pwd, 1);
    tfi_task_set_cwd(t, "/");
    tfi_task_set_stdio(t, 1, p, NULL);
    tfi_task_launch(t);
    tfi_fh_read_to_end(tfi_pipe_reader(p), &d);
    CHECK(!strcmp((char *)d.bytes, "/\n"), "cwd: %s", d.bytes);
    tfi_data_free(&d);
    tfi_task_wait(t);
    tfi_pipe_release(p);
    tfi_task_release(t);

    /* No descriptor beyond 0-2 leaks into the child, though the parent holds pipes. */
    tfi_pipe *extra = tfi_pipe_create();
    const char *fds[1] = {"fds"};
    out = run_child(fds, 1, "", &st, &why);
    CHECK(!strcmp(out, "none\n"), "fd leak: %s", out);
    free(out);
    tfi_pipe_release(extra);

    /* stderr on its own pipe */
    t = tfi_task_create();
    tfi_pipe *o = tfi_pipe_create(), *e = tfi_pipe_create();
    const char *se[2] = {"stderr", "to-stderr"};
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, se, 2);
    tfi_task_set_stdio(t, 1, o, NULL);
    tfi_task_set_stdio(t, 2, e, NULL);
    tfi_task_launch(t);
    tfi_data d1, d2;
    tfi_fh_read_to_end(tfi_pipe_reader(o), &d1);
    tfi_fh_read_to_end(tfi_pipe_reader(e), &d2);
    CHECK(!strcmp((char *)d1.bytes, "ok\n") && !strcmp((char *)d2.bytes, "to-stderr\n"), "stderr split");
    tfi_data_free(&d1);
    tfi_data_free(&d2);
    tfi_task_wait(t);
    tfi_pipe_release(o);
    tfi_pipe_release(e);
    tfi_task_release(t);

    /* null device as stdin: cat sees EOF at once */
    t = tfi_task_create();
    o = tfi_pipe_create();
    tfi_fh *nul = tfi_fh_null_device();
    const char *catv[1] = {"cat"};
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, catv, 1);
    tfi_task_set_stdio(t, 0, NULL, nul);
    tfi_task_set_stdio(t, 1, o, NULL);
    tfi_task_launch(t);
    tfi_fh_read_to_end(tfi_pipe_reader(o), &d);
    CHECK(d.len == 0, "null stdin gave %zu bytes", d.len);
    tfi_data_free(&d);
    tfi_task_wait(t);
    tfi_fh_release(nul);
    tfi_pipe_release(o);
    tfi_task_release(t);

    /* status queries, terminate, handler */
    t = tfi_task_create();
    s = tfi_task_status(t, &st, &why);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT && !strcmp(tfi_last_reason(), "task not launched"), "status before launch");
    s = tfi_task_launch(t);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT && !strcmp(tfi_last_reason(), "must provide launch path"), "no path");
    const char *sl[1] = {"sleep"};
    tfi_task_set_path(t, child_path);
    tfi_task_set_arguments(t, sl, 1);
    tfi_task_set_termination_handler(t, on_exit_handler, NULL);
    CHECK(tfi_task_launch(t) == TFI_OK, "sleep launch");
    CHECK(tfi_task_is_running(t) && tfi_task_pid(t) > 0, "running");
    s = tfi_task_status(t, &st, &why);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT && !strcmp(tfi_last_reason(), "task still running"), "status while running");
    CHECK(tfi_task_suspend(t) && tfi_task_suspend(t), "suspend nested");
    CHECK(tfi_task_resume(t) && tfi_task_resume(t) && !tfi_task_resume(t), "resume balanced");
    CHECK(tfi_task_terminate(t) == TFI_OK, "terminate");
    tfi_task_wait(t);
    CHECK(tfi_task_status(t, &st, &why) == TFI_OK && st == SIGTERM && why == TFI_TERM_UNCAUGHT_SIGNAL,
          "terminated: %d %d", st, why);
    CHECK(handler_runs == 1 && handler_saw_done, "handler ran once with status (%d)", handler_runs);
    CHECK(!tfi_task_is_running(t), "not running");
    tfi_task_release(t);

    /* unlaunchable executables are NSErrors, not crashes */
    t = tfi_task_create();
    tfi_task_set_path(t, "/nonexistent/n08-tool");
    s = tfi_task_launch(t);
    tfi_error er = tfi_last_error();
    CHECK(s == TFI_ERROR && !strcmp(er.domain, TFI_COCOA_DOMAIN) && er.code == TFI_FILE_NO_SUCH_FILE,
          "missing: %d %ld", s, er.code);
    CHECK(!tfi_task_is_running(t) && tfi_task_pid(t) == 0, "missing not running");
    tfi_task_release(t);
    char tmpl[] = "/tmp/n08-noexecXXXXXX";
    int fd = mkstemp(tmpl);
    close(fd);
    chmod(tmpl, 0644);
    t = tfi_task_create();
    tfi_task_set_path(t, tmpl);
    s = tfi_task_launch(t);
    er = tfi_last_error();
    CHECK(s == TFI_ERROR && er.code == TFI_FILE_READ_NO_PERMISSION, "not executable: %d %ld", s, er.code);
    tfi_task_release(t);
    unlink(tmpl);

    /* file handle errors */
    p = tfi_pipe_create();
    tfi_fh_close(tfi_pipe_reader(p));
    s = tfi_fh_write(tfi_pipe_writer(p), "x", 1);
    CHECK(s == TFI_EXC_FILE_HANDLE_OP, "write to widowed pipe: %d", s);
    s = tfi_fh_read_to_end(tfi_pipe_reader(p), &d);
    CHECK(s == TFI_EXC_FILE_HANDLE_OP && !strcmp(tfi_last_reason(), "file handle is closed"), "read closed");
    tfi_pipe_release(p);

    /* availableData returns what is there, then EOF as empty data */
    p = tfi_pipe_create();
    tfi_fh_write(tfi_pipe_writer(p), "abc", 3);
    tfi_fh_available(tfi_pipe_reader(p), &d);
    CHECK(d.len == 3 && !memcmp(d.bytes, "abc", 3), "available");
    tfi_data_free(&d);
    tfi_fh_close(tfi_pipe_writer(p));
    tfi_fh_available(tfi_pipe_reader(p), &d);
    CHECK(d.len == 0, "available at EOF");
    tfi_data_free(&d);
    tfi_pipe_release(p);

    /* stdio misuse */
    t = tfi_task_create();
    p = tfi_pipe_create();
    tfi_fh *fh = tfi_fh_create(dup(1), true);
    CHECK(tfi_task_set_stdio(t, 1, p, fh) == TFI_EXC_INVALID_ARGUMENT, "pipe and handle");
    CHECK(tfi_task_set_stdio(t, 3, p, NULL) == TFI_EXC_INVALID_ARGUMENT, "stream 3");
    tfi_fh_release(fh);
    tfi_pipe_release(p);
    tfi_task_release(t);

    /* many children with piped data, concurrently reaped */
    enum { N = 16 };
    tfi_task *ts[N];
    tfi_pipe *ps[N];
    for (int i = 0; i < N; i++) {
        char num[16];
        snprintf(num, sizeof num, "%d", i);
        const char *a[2] = {"exit", num};
        ts[i] = tfi_task_create();
        ps[i] = tfi_pipe_create();
        tfi_task_set_path(ts[i], child_path);
        tfi_task_set_arguments(ts[i], a, 2);
        tfi_task_set_stdio(ts[i], 1, ps[i], NULL);
        tfi_task_launch(ts[i]);
    }
    int good = 0;
    for (int i = 0; i < N; i++) {
        tfi_task_wait(ts[i]);
        good += tfi_task_status(ts[i], &st, &why) == TFI_OK && st == i;
        tfi_pipe_release(ps[i]);
        tfi_task_release(ts[i]);
    }
    CHECK(good == N, "concurrent children %d/%d", good, N);
}

/* ---- coder ------------------------------------------------------------------------ */

static tfi_val *sample(void) {
    tfi_val *k[2] = {tfi_string("k"), tfi_string("emoji")};
    tfi_val *v[2] = {tfi_number_double(1.5), tfi_string("caf\xc3\xa9 \xf0\x9f\x9a\x80")};
    tfi_val *items[5] = {tfi_string("a\"b"), tfi_number_int(-7), tfi_data_val("\x00\xff", 2),
                         tfi_dict(2, k, v), widget("w", 9)};
    return tfi_array(5, items);
}

static void group_coder(void) {
    register_classes();
    tfi_val *v = sample();
    tfi_data b = {0};
    CHECK(tfi_val_encode(v, &b), "encode");
    size_t used = 0;
    tfi_val *back = tfi_val_decode(b.bytes, b.len, &used);
    CHECK(back && used == b.len && tfi_val_equal(v, back), "round trip");
    char *d = back ? tfi_val_describe(back) : NULL;
    CHECK(d && !strcmp(d, "[@\"a\\\"b\", @(-7), <00ff>, {@\"k\": @(1.5), @\"emoji\": @\"caf\xc3\xa9 \xf0\x9f\x9a\x80\"}, "
                          "<Widget name=@\"w\" size=@(9)>]"),
          "describe: %s", d);
    free(d);
    tfi_val_free(back);
    /* every strict prefix is refused */
    int prefixes_ok = 0;
    for (size_t n = 0; n < b.len; n++) {
        tfi_val *x = tfi_val_decode(b.bytes, n, NULL);
        prefixes_ok += x == NULL;
        tfi_val_free(x);
    }
    CHECK(prefixes_ok == (int)b.len, "truncations refused %d/%zu", prefixes_ok, b.len);
    tfi_data_free(&b);
    tfi_val_free(v);

    /* malformed inputs */
    static const uint8_t bad_utf8[] = {TFI_V_STRING, 2, 0, 0, 0, 0xc0, 0x80};
    static const uint8_t nil_in_array[] = {TFI_V_ARRAY, 1, 0, 0, 0, TFI_V_NIL};
    static const uint8_t scalar_in_array[] = {TFI_V_ARRAY, 1, 0, 0, 0, TFI_V_BOOL, 1};
    static const uint8_t huge_count[] = {TFI_V_ARRAY, 0xff, 0xff, 0xff, 0xff, TFI_V_NULL};
    static const uint8_t bad_bool[] = {TFI_V_BOOL, 2};
    static const uint8_t bad_tag[] = {99};
    static const uint8_t empty_class[] = {TFI_V_OBJECT, 0, 0, 0, 0, 0, 0, 0, 0};
    static const uint8_t surrogate[] = {TFI_V_STRING, 3, 0, 0, 0, 0xed, 0xa0, 0x80};
    const struct { const char *name; const uint8_t *p; size_t n; } bad[] = {
        {"bad utf8", bad_utf8, sizeof bad_utf8}, {"nil in array", nil_in_array, sizeof nil_in_array},
        {"scalar in array", scalar_in_array, sizeof scalar_in_array},
        {"huge count", huge_count, sizeof huge_count}, {"bad bool", bad_bool, sizeof bad_bool},
        {"bad tag", bad_tag, sizeof bad_tag}, {"empty class", empty_class, sizeof empty_class},
        {"surrogate", surrogate, sizeof surrogate},
    };
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        tfi_val *x = tfi_val_decode(bad[i].p, bad[i].n, NULL);
        CHECK(!x, "malformed accepted: %s", bad[i].name);
        tfi_val_free(x);
    }
    /* depth limit: 33 nested arrays are refused, 32 accepted */
    for (int depth = 32; depth <= 34; depth++) {
        tfi_val *x = tfi_null();
        for (int i = 0; i < depth; i++) x = tfi_array(1, &x);
        tfi_data e = {0};
        bool enc_ok = tfi_val_encode(x, &e);
        CHECK(enc_ok == (depth <= TFI_MAX_DEPTH), "depth %d encode %d", depth, enc_ok);
        tfi_data_free(&e);
        tfi_val_free(x);
    }

    /* secure coding */
    char why[256];
    tfi_classes strs = tfi_classes_of("NSString", NULL);
    tfi_classes arr_str = tfi_classes_of("NSArray", "NSString", NULL);
    tfi_classes wid = tfi_classes_of("Widget", NULL);
    tfi_val *s = tfi_string("x");
    CHECK(tfi_secure_check(s, &strs, why, sizeof why), "string in {NSString}");
    tfi_val *n = tfi_number_int(1);
    CHECK(!tfi_secure_check(n, &strs, why, sizeof why) &&
              !strcmp(why, "value of class 'NSNumber' is not in the allowed set {NSString}"),
          "number refused: %s", why);
    tfi_val *a2[2] = {tfi_string("a"), tfi_number_int(2)};
    tfi_val *arr = tfi_array(2, a2);
    CHECK(!tfi_secure_check(arr, &arr_str, why, sizeof why), "number inside array refused");
    tfi_val *w = widget("w", 1);
    CHECK(tfi_secure_check(w, &wid, why, sizeof why), "widget ok: %s", why);
    const char *keys[2] = {"name", "size"};
    tfi_val *bad_fields[2] = {tfi_number_int(1), tfi_number_int(2)};
    tfi_val *wbad = tfi_object("Widget", 2, keys, bad_fields);
    CHECK(!tfi_secure_check(wbad, &wid, why, sizeof why), "widget field class refused");
    const char *ek = "extra";
    tfi_val *ev = tfi_object("Secret", 0, NULL, NULL);
    tfi_val *wextra = tfi_object("Widget", 1, &ek, &ev);
    CHECK(tfi_secure_check(wextra, &wid, why, sizeof why), "unread key ignored: %s", why);
    tfi_val *big = tfi_object("BigWidget", 0, NULL, NULL);
    CHECK(tfi_secure_check(big, &wid, why, sizeof why), "subclass admitted: %s", why);
    tfi_classes leg = tfi_classes_of("Legacy", NULL);
    tfi_val *lg = tfi_object("Legacy", 0, NULL, NULL);
    CHECK(!tfi_secure_check(lg, &leg, why, sizeof why) &&
              !strcmp(why, "class 'Legacy' does not adopt NSSecureCoding"),
          "legacy refused: %s", why);
    tfi_classes unk = tfi_classes_of("Unknown", NULL);
    tfi_val *u = tfi_object("Unknown", 0, NULL, NULL);
    CHECK(!tfi_secure_check(u, &unk, why, sizeof why), "unknown class refused");
    tfi_val *vs[] = {s, n, arr, w, wbad, wextra, big, lg, u};
    for (size_t i = 0; i < sizeof vs / sizeof *vs; i++) tfi_val_free(vs[i]);
    tfi_val *pl_k[1] = {tfi_string("w")};
    tfi_val *pl_v[1] = {widget("x", 1)};
    tfi_val *notpl = tfi_dict(1, pl_k, pl_v);
    CHECK(!tfi_val_is_plist(notpl), "widget not plist");
    tfi_val_free(notpl);
}

/* Fixed vectors for the independent model (tests/model.py). */
static void group_vectors(void) {
    register_classes();
    struct { const char *name; tfi_val *v; } vs[] = {
        {"nil", tfi_nil()},
        {"string", tfi_string("hello")},
        {"number", tfi_number_int(-2)},
        {"double", tfi_number_double(0.5)},
        {"sample", sample()},
    };
    for (size_t i = 0; i < sizeof vs / sizeof *vs; i++) {
        tfi_data b = {0};
        tfi_val_encode(vs[i].v, &b);
        printf("vector %s ", vs[i].name);
        for (size_t k = 0; k < b.len; k++) printf("%02x", b.bytes[k]);
        printf("\n");
        tfi_data_free(&b);
        tfi_val_free(vs[i].v);
    }
}

/* ---- XPC ------------------------------------------------------------------------------- */

static atomic_int interrupted_calls, invalidated_calls;
static void on_interrupted(void *ctx) { (void)ctx; atomic_fetch_add(&interrupted_calls, 1); }
static void on_invalidated(void *ctx) { (void)ctx; atomic_fetch_add(&invalidated_calls, 1); }

static void raw_recv(void *ctx, const uint8_t *b, size_t n) { (void)ctx; (void)b; (void)n; }

#define CONC_K 50
static atomic_int conc_good;
static void *conc_worker(void *arg) {
    tfi_conn *c = arg;
    for (int k = 0; k < CONC_K; k++) {
        char in[32], want[40], buf[128];
        snprintf(in, sizeof in, "t%lx-%d", (unsigned long)pthread_self() % 1000, k);
        snprintf(want, sizeof want, "@\"%s\"", in);
        for (char *q = want; *q; q++)
            if (*q >= 'a' && *q <= 'z') *q -= 32;
        call1(c, "upperString:withReply:", tfi_string(in), k % 2, buf, sizeof buf);
        if (!strcmp(buf, want)) atomic_fetch_add(&conc_good, 1);
    }
    return NULL;
}

static void group_xpc(void) {
    xpc_setup();
    char buf[512];
    tfi_conn *c = client();
    tfi_conn_set_handlers(c, on_interrupted, on_invalidated, NULL);

    call1(c, "upperString:withReply:", tfi_string("abc"), false, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"ABC\""), "async upper: %s", buf);
    call1(c, "upperString:withReply:", NULL, true, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"\""), "nil argument: %s", buf);
    call1(c, "makeWidget:withReply:", tfi_string("cog"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "<Widget name=@\"cog\" size=@(3)>"), "widget: %s", buf);
    /* default collection set admits plist contents */
    tfi_val *items[3] = {tfi_string("a"), tfi_number_int(1), tfi_string("c")};
    call1(c, "count:withReply:", tfi_array(3, items), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "3"), "count: %s", buf);

    /* proxy misuse raises in the caller */
    tfi_val *one = tfi_string("x");
    tfi_status s = tfi_conn_call(c, "noSuchSelector:", 1, &one, NULL, NULL, NULL, false);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT, "unknown selector");
    s = tfi_conn_call(c, "sum:and:withReply:", 1, &one, NULL, NULL, NULL, false);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT, "arity");
    tfi_val *wrong[2] = {one, one};
    s = tfi_conn_call(c, "sum:and:withReply:", 2, wrong, NULL, NULL, NULL, false);
    CHECK(s == TFI_EXC_INVALID_ARGUMENT, "scalar type");
    tfi_val_free(one);
    tfi_classes cl = tfi_classes_of("NSString", NULL);
    CHECK(tfi_interface_set_classes(client_iface, "nope", 0, false, &cl) == TFI_EXC_INVALID_ARGUMENT, "set unknown");
    CHECK(tfi_interface_set_classes(client_iface, "sum:and:withReply:", 0, false, &cl) == TFI_EXC_INVALID_ARGUMENT,
          "set scalar");
    CHECK(tfi_interface_set_classes(client_iface, "ping", 0, true, &cl) == TFI_EXC_INVALID_ARGUMENT, "set no reply");

    /* one-way message */
    tfi_conn_call(c, "ping", 0, NULL, NULL, NULL, NULL, false);
    call1(c, "upperString:withReply:", tfi_string("sync"), true, buf, sizeof buf);
    CHECK(atomic_load(&pings) == 1, "ping delivered before the next reply (%d)", atomic_load(&pings));

    /* The receiver checks arguments: a Widget where NSString is declared is dropped. */
    unsigned long before = tfi_xpc_dropped();
    capture cap;
    cap_init(&cap);
    tfi_val *wa = widget("evil", 1);
    tfi_conn_call(c, "upperString:withReply:", 1, &wa, cap_reply, cap_err, &cap, false);
    tfi_val_free(wa);
    call1(c, "upperString:withReply:", tfi_string("after"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"AFTER\"") && tfi_xpc_dropped() == before + 1 && cap.replies + cap.errors == 0,
          "bad argument dropped by the service: %s drops=%lu", buf, tfi_xpc_dropped() - before);
    char last[256];
    tfi_xpc_last_drop(last, sizeof last);
    CHECK(strstr(last, "class 'Widget' is not in the allowed set {NSString}") != NULL, "drop reason: %s", last);

    /* Interruption: the service goes away; pending and future calls see it; the
     * connection reconnects on the next call. */
    tfi_conn_call(c, "crash", 0, NULL, NULL, NULL, NULL, false);
    CHECK(cap_wait(&cap, 1) && cap.errors == 1 && cap.code == TFI_XPC_INTERRUPTED,
          "pending call interrupted: %d %ld", cap.errors, cap.code);
    for (int i = 0; i < 100 && atomic_load(&interrupted_calls) == 0; i++) usleep(10000);
    CHECK(atomic_load(&interrupted_calls) == 1, "interruption handler");
    call1(c, "upperString:withReply:", tfi_string("again"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"AGAIN\""), "reconnect: %s", buf);
    CHECK(tfi_conn_is_valid(c), "still valid");

    /* invalidate: pending calls and later calls get 4099 */
    tfi_conn_invalidate(c);
    CHECK(atomic_load(&invalidated_calls) == 1 && !tfi_conn_is_valid(c), "invalidated");
    call1(c, "upperString:withReply:", tfi_string("late"), false, buf, sizeof buf);
    CHECK(!strcmp(buf, "error 4099"), "after invalidate: %s", buf);
    tfi_conn_release(c);

    /* undeclared service */
    int refused = stub_xpc_refused();
    tfi_conn *u = tfi_conn_create("com.tirol.n08.undeclared");
    tfi_conn_set_remote_interface(u, client_iface);
    atomic_store(&invalidated_calls, 0);
    tfi_conn_set_handlers(u, NULL, on_invalidated, NULL);
    tfi_conn_resume(u);
    call1(u, "upperString:withReply:", tfi_string("x"), false, buf, sizeof buf);
    CHECK(!strcmp(buf, "error 4099") && atomic_load(&invalidated_calls) == 1 && stub_xpc_refused() == refused + 1,
          "undeclared: %s", buf);
    tfi_conn_release(u);

    /* raw garbage sent to the service is dropped without harm */
    const tfi_xpc_ops *ops = stub_xpc_ops();
    long err = 0;
    tfi_conn *c2 = client();
    before = tfi_xpc_dropped();
    void *ch = ops->connect(SERVICE, raw_recv, NULL, &err);
    static const uint8_t junk[] = "TFX0\x01garbage";
    CHECK(ch && ops->send(ch, junk, sizeof junk) == 0, "raw send");
    for (int i = 0; i < 200 && tfi_xpc_dropped() == before; i++) usleep(10000);
    call1(c2, "upperString:withReply:", tfi_string("fine"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"FINE\"") && tfi_xpc_dropped() == before + 1, "garbage dropped: %s %lu", buf,
          tfi_xpc_dropped() - before);
    if (ch) ops->close(ch);
    tfi_conn_invalidate(c2);
    tfi_conn_release(c2);

    /* concurrency: 8 threads x 50 calls on one connection, replies matched to calls */
    c = client();
    enum { T = 8 };
    pthread_t th[T];
    atomic_store(&conc_good, 0);
    for (int i = 0; i < T; i++) pthread_create(&th[i], NULL, conc_worker, c);
    for (int i = 0; i < T; i++) pthread_join(th[i], NULL);
    CHECK(atomic_load(&conc_good) == T * CONC_K, "concurrent calls %d/%d", atomic_load(&conc_good), T * CONC_K);
    tfi_conn_invalidate(c);
    tfi_conn_release(c);
    xpc_teardown();
}

/* ---- the negative control ----------------------------------------------------------- */

static void group_negative(void) {
    xpc_setup();
    char buf[512], last[256];
    tfi_conn *c = client();
    unsigned long before = tfi_xpc_dropped();

    /* A reply carrying a Secret where the interface declares NSString is refused:
     * the reply block never runs; the error handler gets NSXPCConnectionReplyInvalid. */
    call1(c, "secretFor:withReply:", tfi_string("k"), false, buf, sizeof buf);
    printf("secretFor reply: %s\n", buf);
    CHECK(!strcmp(buf, "error 4101"), "disallowed reply class refused: %s", buf);
    tfi_xpc_last_drop(last, sizeof last);
    CHECK(tfi_xpc_dropped() == before + 1 &&
              strstr(last, "Exception caught during decoding of reply to message 'secretFor:withReply:'") &&
              strstr(last, "value of class 'Secret' is not in the allowed set {NSString}"),
          "drop logged: %s", last);

    /* Same, synchronous proxy. */
    call1(c, "secretFor:withReply:", tfi_string("k"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "error 4101"), "sync refused: %s", buf);

    /* A class smuggled inside an allowed collection is refused too. */
    call1(c, "words:withReply:", tfi_string("a Secret"), false, buf, sizeof buf);
    printf("words with Secret reply: %s\n", buf);
    CHECK(!strcmp(buf, "error 4101"), "nested disallowed class refused: %s", buf);

    /* Allowing the class makes the same reply acceptable (the control's other half). */
    tfi_classes with_secret = tfi_classes_of("NSArray", "NSString", "Secret", NULL);
    tfi_interface_set_classes(client_iface, "words:withReply:", 0, true, &with_secret);
    call1(c, "words:withReply:", tfi_string("a Secret"), false, buf, sizeof buf);
    CHECK(!strcmp(buf, "[@\"a\", <Secret payload=<6b3379>>]"), "allowed when listed: %s", buf);

    /* Listing a class that does not adopt NSSecureCoding does not make it decodable. */
    tfi_classes legacy = tfi_classes_of("NSString", "Legacy", NULL);
    tfi_interface_set_classes(client_iface, "secretFor:withReply:", 0, true, &legacy);
    call1(c, "secretFor:withReply:", tfi_string("legacy"), false, buf, sizeof buf);
    tfi_xpc_last_drop(last, sizeof last);
    CHECK(!strcmp(buf, "error 4101") && strstr(last, "does not adopt NSSecureCoding"), "legacy: %s / %s", buf, last);

    /* The connection is still usable afterwards. */
    call1(c, "upperString:withReply:", tfi_string("ok"), true, buf, sizeof buf);
    CHECK(!strcmp(buf, "@\"OK\""), "usable after refusal: %s", buf);
    tfi_conn_invalidate(c);
    tfi_conn_release(c);
    xpc_teardown();
}

/* ---- distributed notifications -------------------------------------------------------- */

typedef struct seen {
    int n;
    char log[1024];
} seen;

static void on_note(void *ctx, const tfi_dnote *n) {
    seen *s = ctx;
    s->n++;
    char *ui = n->user_info ? tfi_val_describe(n->user_info) : strdup("nil");
    char line[256];
    snprintf(line, sizeof line, "%s|%s|%s;", n->name, n->object ? n->object : "nil", ui);
    strncat(s->log, line, sizeof s->log - strlen(s->log) - 1);
    free(ui);
}

static void drain(void) { stub_main_run(0.2, NULL, NULL); }

static void group_dnc(void) {
    CHECK(tfi_dnc_default() == NULL, "no distnoted: no center");
    CHECK(tfi_distnoted_start(), "distnoted");
    tfi_dnc *a = tfi_dnc_default();   /* this process */
    tfi_dnc *b = tfi_dnc_open();      /* another process */
    CHECK(a && b, "centers");
    seen sb = {0}, sa = {0}, sall = {0}, sobj = {0};
    unsigned long tb = tfi_dnc_add_observer(b, "com.tirol.n08.ping", NULL, TFI_SUSPEND_COALESCE, on_note, &sb);
    tfi_dnc_add_observer(a, "com.tirol.n08.ping", NULL, TFI_SUSPEND_COALESCE, on_note, &sa);
    tfi_dnc_add_observer(b, NULL, NULL, TFI_SUSPEND_HOLD, on_note, &sall);
    tfi_dnc_add_observer(b, "com.tirol.n08.ping", "only-me", TFI_SUSPEND_HOLD, on_note, &sobj);
    tfi_dnc_sync(a);
    tfi_dnc_sync(b);
    tfi_val *k[1] = {tfi_string("n")};
    tfi_val *v[1] = {tfi_number_int(1)};
    tfi_val *ui = tfi_dict(1, k, v);
    CHECK(tfi_dnc_post(a, "com.tirol.n08.ping", "sender", ui, false) == TFI_OK, "post");
    tfi_dnc_post(a, "com.tirol.n08.other", NULL, NULL, false);
    tfi_dnc_post(a, "com.tirol.n08.ping", "only-me", NULL, false);
    tfi_dnc_sync(a);
    tfi_dnc_sync(b);
    drain();
    CHECK(!strcmp(sb.log, "com.tirol.n08.ping|sender|{@\"n\": @(1)};com.tirol.n08.ping|only-me|nil;"), "b: %s", sb.log);
    CHECK(sa.n == 2, "poster observes itself: %d", sa.n);
    CHECK(sall.n == 3, "nil name matches all: %d", sall.n);
    CHECK(!strcmp(sobj.log, "com.tirol.n08.ping|only-me|nil;"), "object filter: %s", sobj.log);

    /* userInfo must be a property list */
    tfi_val *wk[1] = {tfi_string("w")};
    tfi_val *wv[1] = {widget("x", 1)};
    tfi_val *bad = tfi_dict(1, wk, wv);
    CHECK(tfi_dnc_post(a, "n", NULL, bad, false) == TFI_EXC_INVALID_ARGUMENT, "non-plist userInfo");
    CHECK(tfi_dnc_post(a, NULL, NULL, NULL, false) == TFI_EXC_INVALID_ARGUMENT, "nil name");
    tfi_val_free(bad);

    /* suspension behaviours */
    tfi_dnc_remove_observer(b, tb);
    seen sd = {0}, sc = {0}, sh = {0}, si = {0};
    tfi_dnc *c = tfi_dnc_open();
    tfi_dnc_add_observer(c, "s", NULL, TFI_SUSPEND_DROP, on_note, &sd);
    tfi_dnc_add_observer(c, "s", NULL, TFI_SUSPEND_COALESCE, on_note, &sc);
    tfi_dnc_add_observer(c, "s", NULL, TFI_SUSPEND_HOLD, on_note, &sh);
    tfi_dnc_add_observer(c, "s", NULL, TFI_SUSPEND_DELIVER_IMMEDIATELY, on_note, &si);
    tfi_dnc_sync(c);
    tfi_dnc_set_suspended(c, true);
    for (int i = 1; i <= 3; i++) {
        char obj[16];
        snprintf(obj, sizeof obj, "%d", i);
        tfi_dnc_post(a, "s", obj, NULL, false);
    }
    tfi_dnc_sync(a);
    tfi_dnc_sync(c);
    drain();
    CHECK(sd.n == 0 && sc.n == 0 && sh.n == 0 && si.n == 3, "while suspended: %d %d %d %d", sd.n, sc.n, sh.n, si.n);
    tfi_dnc_post(a, "s", "now", NULL, true);   /* deliverImmediately overrides suspension */
    tfi_dnc_sync(a);
    tfi_dnc_sync(c);
    drain();
    CHECK(sh.n == 1 && sd.n == 1, "deliverImmediately: hold %d drop %d", sh.n, sd.n);
    tfi_dnc_set_suspended(c, false);
    drain();
    CHECK(sd.n == 1, "drop: %d", sd.n);
    CHECK(!strcmp(sc.log, "s|now|nil;s|3|nil;"), "coalesce: %s", sc.log);
    CHECK(!strcmp(sh.log, "s|now|nil;s|1|nil;s|2|nil;s|3|nil;"), "hold: %s", sh.log);

    /* removed observers get nothing, even if already queued */
    int before = sb.n;
    tfi_dnc_post(a, "com.tirol.n08.ping", NULL, NULL, false);
    tfi_dnc_sync(a);
    tfi_dnc_sync(b);
    drain();
    CHECK(sb.n == before, "removed observer");

    tfi_val_free(ui);
    tfi_dnc_close(c);
    tfi_dnc_close(b);
    tfi_dnc_reset();
    tfi_distnoted_stop();
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s CHILD [group]\n", argv[0]);
        return 2;
    }
    child_path = argv[1];
    const char *g = argc > 2 ? argv[2] : "all";
    signal(SIGPIPE, SIG_IGN);
    alarm(60);   /* a hang is a failure */
    tfi_set_spawn_ops(stub_spawn_ops());
    tfi_set_xpc_ops(stub_xpc_ops());
    tfi_set_main_ops(stub_main_ops());
    setvbuf(stdout, NULL, _IOLBF, 0);
    bool all = !strcmp(g, "all");
    if (!strcmp(g, "positive")) {
        group_positive();
        return failures ? 1 : 0;
    }
    if (!strcmp(g, "decode") && argc > 3) {   /* decode HEX: prints accept/reject */
        size_t n = strlen(argv[3]) / 2;
        uint8_t *b = malloc(n + 1);
        for (size_t i = 0; i < n; i++) sscanf(argv[3] + 2 * i, "%2hhx", &b[i]);
        size_t used = 0;
        tfi_val *v = tfi_val_decode(b, n, &used);
        printf("%s\n", v && used == n ? "accept" : "reject");
        tfi_val_free(v);
        free(b);
        return 0;
    }
    if (!strcmp(g, "vectors")) {
        group_vectors();
        return 0;
    }
    if (all || !strcmp(g, "task")) group_task();
    if (all || !strcmp(g, "coder")) group_coder();
    if (all || !strcmp(g, "xpc")) group_xpc();
    if (all || !strcmp(g, "negative")) group_negative();
    if (all || !strcmp(g, "dnc")) group_dnc();
    if (!strcmp(g, "unsupported")) tfi_task_set_pty(NULL);
    printf("%s: %d checks, %d failures\n", g, checks, failures);
    return failures ? 1 : 0;
}
