/* STUB, see stub_runloop.h. One loop per thread, in thread-local storage. */
#include "stub_runloop.h"

#include <stdlib.h>
#include <string.h>

#define MAX_OBS 8
#define MAX_COMMON 8

typedef struct stub_rl {
    const char *mode;
    const char *activity;
    const char *common[MAX_COMMON];
    size_t ncommon;
    struct { unsigned mask; trnq_observer_fn fn; void *ctx; } obs[MAX_OBS];
    size_t nobs;
    unsigned wakeups;
} stub_rl;

static _Thread_local stub_rl t_rl;

static void *cur(void) { return &t_rl; }
static const char *cur_mode(void *rl) { return ((stub_rl *)rl)->mode; }
static bool is_common(void *p, const char *mode) {
    stub_rl *rl = p;
    if (strcmp(mode, TRNQ_DEFAULT_MODE) == 0) return true;
    for (size_t i = 0; i < rl->ncommon; i++)
        if (strcmp(rl->common[i], mode) == 0) return true;
    return false;
}
static bool add_obs(void *p, unsigned mask, trnq_observer_fn fn, void *ctx) {
    stub_rl *rl = p;
    if (rl->nobs == MAX_OBS) return false;
    rl->obs[rl->nobs].mask = mask;
    rl->obs[rl->nobs].fn = fn;
    rl->obs[rl->nobs].ctx = ctx;
    rl->nobs++;
    return true;
}
static void rm_obs(void *p, void *ctx) {
    stub_rl *rl = p;
    for (size_t i = 0; i < rl->nobs; i++)
        if (rl->obs[i].ctx == ctx) {
            memmove(&rl->obs[i], &rl->obs[i + 1], (rl->nobs - i - 1) * sizeof rl->obs[0]);
            rl->nobs--;
            return;
        }
}
static void wake(void *p) { ((stub_rl *)p)->wakeups++; }

static const trnq_runloop_ops g_ops = {cur, cur_mode, is_common, add_obs, rm_obs, wake};
const trnq_runloop_ops *stub_rl_ops(void) { return &g_ops; }

void stub_rl_add_common(const char *mode) {
    if (t_rl.ncommon < MAX_COMMON) t_rl.common[t_rl.ncommon++] = mode;
}

static void fire(unsigned act, const char *name) {
    const char *saved = t_rl.activity;
    t_rl.activity = name;
    /* Snapshot: observers added during this activity start at the next one. */
    size_t n = t_rl.nobs;
    for (size_t i = 0; i < n && i < t_rl.nobs; i++)
        if (t_rl.obs[i].mask & act) t_rl.obs[i].fn(&t_rl, act, t_rl.obs[i].ctx);
    t_rl.activity = saved;
}

void stub_rl_pass(const char *mode, stub_callout timer, stub_callout source, void *ctx) {
    const char *saved_mode = t_rl.mode, *saved_act = t_rl.activity;
    t_rl.mode = mode;
    t_rl.activity = NULL;
    fire(TRNQ_ACT_ENTRY, "entry");
    fire(TRNQ_ACT_BEFORE_TIMERS, "beforeTimers");
    if (timer) { t_rl.activity = "timer"; timer(ctx); t_rl.activity = NULL; }
    fire(TRNQ_ACT_BEFORE_SOURCES, "beforeSources");
    if (source) { t_rl.activity = "source"; source(ctx); t_rl.activity = NULL; }
    fire(TRNQ_ACT_BEFORE_WAITING, "beforeWaiting");
    fire(TRNQ_ACT_AFTER_WAITING, "afterWaiting");
    fire(TRNQ_ACT_EXIT, "exit");
    t_rl.mode = saved_mode;
    t_rl.activity = saved_act;
}

const char *stub_rl_activity(void) { return t_rl.activity ? t_rl.activity : "now"; }
unsigned stub_rl_wakeups(void) { return t_rl.wakeups; }
size_t stub_rl_observers(void) { return t_rl.nobs; }
