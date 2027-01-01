/* Scripted driver for tests/vectors.json (run by tests/run_vectors.py).
 * Reads one command per line on stdin, prints what the centre receives.
 *
 *   common MODE                      add MODE to this thread's common modes
 *   enqueue STYLE NAME SENDER MASK [MODES]
 *                                    STYLE now|asap|idle, SENDER s1..s4|-,
 *                                    MASK none|name|sender|both, MODES a,b
 *   dequeue NAME SENDER MASK         prints "dequeued N"
 *   pending                          prints "pending asap=N idle=M"
 *   at timer|source CMD              one-shot callout in the next pass
 *   on NAME CMD                      one-shot: run CMD when NAME is delivered
 *   pass MODE                        one run-loop pass in MODE
 *   thread CMD ; CMD ...             run in a new thread (own loop and queue)
 *   live                             prints retained sender references
 * Modes: default, common, tracking, modal (or a literal name).
 * Output: "post THREAD NAME SENDER ACTIVITY", "refused", "dequeued N", ...
 */
#define _GNU_SOURCE
#include "stub_runloop.h"
#include "trnq.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXL 512

typedef struct sender { const char *name; atomic_int refs; } sender;
static sender g_senders[4] = {{"s1", 0}, {"s2", 0}, {"s3", 0}, {"s4", 0}};
static pthread_mutex_t g_out = PTHREAD_MUTEX_INITIALIZER;
static atomic_int g_thread_no;
static _Thread_local char t_tag[16] = "main";

static void *h_retain(void *o) { atomic_fetch_add(&((sender *)o)->refs, 1); return o; }
static void h_release(void *o) { atomic_fetch_sub(&((sender *)o)->refs, 1); }

static void out(const char *fmt, const char *a, const char *b, const char *c, const char *d) {
    pthread_mutex_lock(&g_out);
    printf(fmt, a, b, c, d);
    fflush(stdout);
    pthread_mutex_unlock(&g_out);
}

static const char *mode_name(const char *s) {
    if (!strcmp(s, "default")) return TRNQ_DEFAULT_MODE;
    if (!strcmp(s, "common")) return TRNQ_COMMON_MODES;
    if (!strcmp(s, "tracking")) return "NSEventTrackingRunLoopMode";
    if (!strcmp(s, "modal")) return "NSModalPanelRunLoopMode";
    return s;
}
static const char *mode_short(const char *s) {
    if (!strcmp(s, TRNQ_DEFAULT_MODE)) return "default";
    if (!strcmp(s, "NSEventTrackingRunLoopMode")) return "tracking";
    if (!strcmp(s, "NSModalPanelRunLoopMode")) return "modal";
    return s;
}

static void *sender_of(const char *s) {
    for (int i = 0; i < 4; i++)
        if (!strcmp(s, g_senders[i].name)) return &g_senders[i];
    if (strcmp(s, "-") != 0) { fprintf(stderr, "bad sender %s\n", s); exit(2); }
    return NULL;
}

/* one-shot hooks, per thread */
typedef struct pending_cmd { char when[16]; char cmd[MAXL]; bool used; } pending_cmd;
static _Thread_local pending_cmd t_at[16];
static _Thread_local size_t t_nat;
static _Thread_local pending_cmd t_on[16];
static _Thread_local size_t t_non;

static void run_line(char *line);

static void center_post(void *center, const char *name, void *object, void *user_info) {
    (void)center;
    (void)user_info;
    out("post %s %s %s %s\n", t_tag, name, object ? ((sender *)object)->name : "-", stub_rl_activity());
    for (size_t i = 0; i < t_non; i++)
        if (!t_on[i].used && !strcmp(t_on[i].when, name)) {
            t_on[i].used = true;
            char buf[MAXL];
            snprintf(buf, sizeof buf, "%s", t_on[i].cmd);
            run_line(buf);
        }
}

static void callout(void *ctx) {
    const char *stage = ctx;
    size_t n = t_nat;
    for (size_t i = 0; i < n; i++)
        if (!t_at[i].used && !strcmp(t_at[i].when, stage)) {
            t_at[i].used = true;
            char buf[MAXL];
            snprintf(buf, sizeof buf, "%s", t_at[i].cmd);
            run_line(buf);
        }
}
static void timer_callout(void *ctx) { (void)ctx; callout("timer"); }
static void source_callout(void *ctx) { (void)ctx; callout("source"); }

static unsigned mask_of(const char *s) {
    if (!strcmp(s, "none")) return TRNQ_NO_COALESCING;
    if (!strcmp(s, "name")) return TRNQ_COALESCE_ON_NAME;
    if (!strcmp(s, "sender")) return TRNQ_COALESCE_ON_SENDER;
    if (!strcmp(s, "both")) return TRNQ_COALESCE_ON_NAME | TRNQ_COALESCE_ON_SENDER;
    return 0x80; /* invalid, exercised by a vector */
}

static void *thread_main(void *arg) {
    char *cmds = arg;
    snprintf(t_tag, sizeof t_tag, "t%d", atomic_fetch_add(&g_thread_no, 1) + 1);
    char *save = NULL;
    for (char *c = strtok_r(cmds, ";", &save); c; c = strtok_r(NULL, ";", &save)) {
        while (*c == ' ') c++;
        run_line(c);
    }
    return NULL; /* the default queue dies here, dropping what is left */
}

static void run_line(char *line) {
    line[strcspn(line, "\n")] = 0;
    while (*line == ' ') line++;
    if (!*line || *line == '#') return;
    char *rest = NULL;
    char *cmd = strtok_r(line, " ", &rest);
    trnq_queue *q = trnq_queue_default();
    if (!strcmp(cmd, "common")) {
        stub_rl_add_common(mode_name(strtok_r(NULL, " ", &rest)));
    } else if (!strcmp(cmd, "enqueue")) {
        const char *st = strtok_r(NULL, " ", &rest), *name = strtok_r(NULL, " ", &rest);
        const char *snd = strtok_r(NULL, " ", &rest), *mk = strtok_r(NULL, " ", &rest);
        const char *ml = strtok_r(NULL, " ", &rest);
        int style = !strcmp(st, "now") ? TRNQ_POST_NOW : !strcmp(st, "asap") ? TRNQ_POST_ASAP
                  : !strcmp(st, "idle") ? TRNQ_POST_WHEN_IDLE : 99;
        const char *modes[TRNQ_MAX_MODES + 4] = {0};
        char mbuf[MAXL];
        const char *const *mp = NULL;
        if (ml) {
            snprintf(mbuf, sizeof mbuf, "%s", ml);
            size_t k = 0;
            char *s2 = NULL;
            if (strcmp(mbuf, "[]") != 0)
                for (char *m = strtok_r(mbuf, ",", &s2); m && k < TRNQ_MAX_MODES + 2; m = strtok_r(NULL, ",", &s2))
                    modes[k++] = mode_name(m);
            mp = modes;
        }
        if (!trnq_enqueue(q, name, sender_of(snd), NULL, style, mask_of(mk), mp)) out("refused %s%s%s%s\n", st, " ", name, "");
    } else if (!strcmp(cmd, "dequeue")) {
        const char *name = strtok_r(NULL, " ", &rest), *snd = strtok_r(NULL, " ", &rest);
        const char *mk = strtok_r(NULL, " ", &rest);
        char n[32];
        snprintf(n, sizeof n, "%zu", trnq_dequeue_matching(q, name, sender_of(snd), mask_of(mk)));
        out("dequeued %s%s%s%s\n", n, "", "", "");
    } else if (!strcmp(cmd, "pending")) {
        char a[32], b[32];
        snprintf(a, sizeof a, "%zu", trnq_queue_pending(q, TRNQ_POST_ASAP));
        snprintf(b, sizeof b, "%zu", trnq_queue_pending(q, TRNQ_POST_WHEN_IDLE));
        out("pending asap=%s idle=%s%s%s\n", a, b, "", "");
    } else if (!strcmp(cmd, "at") || !strcmp(cmd, "on")) {
        pending_cmd *arr = !strcmp(cmd, "at") ? t_at : t_on;
        size_t *n = !strcmp(cmd, "at") ? &t_nat : &t_non;
        if (*n == 16) { fprintf(stderr, "too many hooks\n"); exit(2); }
        snprintf(arr[*n].when, sizeof arr[*n].when, "%s", strtok_r(NULL, " ", &rest));
        snprintf(arr[*n].cmd, sizeof arr[*n].cmd, "%s", rest ? rest : "");
        arr[*n].used = false;
        (*n)++;
    } else if (!strcmp(cmd, "pass")) {
        const char *m = mode_name(strtok_r(NULL, " ", &rest));
        out("pass %s %s%s%s\n", t_tag, mode_short(m), "", "");
        stub_rl_pass(m, timer_callout, source_callout, NULL);
    } else if (!strcmp(cmd, "thread")) {
        char *copy = strdup(rest ? rest : "");
        pthread_t th;
        if (!copy || pthread_create(&th, NULL, thread_main, copy) != 0) abort();
        pthread_join(th, NULL);
        free(copy);
    } else if (!strcmp(cmd, "live")) {
        char n[32];
        int sum = 0;
        for (int i = 0; i < 4; i++) sum += atomic_load(&g_senders[i].refs);
        snprintf(n, sizeof n, "%d", sum);
        out("live %s%s%s%s\n", n, "", "", "");
    } else {
        fprintf(stderr, "unknown command %s\n", cmd);
        exit(2);
    }
}

static void *h_retain_any(void *o) { return h_retain(o); }

int main(void) {
    static const trnq_object_hooks hooks = {h_retain_any, h_release};
    trnq_set_object_hooks(&hooks);
    trnq_set_runloop_ops(stub_rl_ops());
    static int center_token;
    trnq_set_default_center(&center_token, center_post);
    char line[MAXL];
    while (fgets(line, sizeof line, stdin)) run_line(line);
    return 0;
}
