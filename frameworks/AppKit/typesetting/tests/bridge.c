// SPDX-License-Identifier: Apache-2.0
// Reuse #381's private visual ordering, switching its test caller to the
// native breaker. The original pack/unpack path is tested separately.
#include "metrics.c"
#include "ct_shaper.h"

typedef struct {
    TsCTShaper ct;
    TsShaper hooks;
    CtLayout *out;
} Capture;

static TsStatus capture_prepare(void *opaque, const TsText *t, TsRange para, bool *starts,
                                int32_t *adv) {
    Capture *c = opaque;
    TsStatus status = c->hooks.prepare(&c->ct, t, para, starts, adv);
    if (status == TS_OK)
        memcpy(c->out->boundary + para.start, starts, (para.length + 1) * sizeof(*starts));
    return status;
}

static TsStatus capture_line(void *opaque, const TsText *t, TsRange para, TsRange range,
                             int32_t *adv) {
    Capture *c = opaque;
    TsStatus status = c->hooks.line(&c->ct, t, para, range, adv);
    if (status == TS_OK)
        memcpy(c->out->advance + range.start, adv, range.length * sizeof(*adv));
    return status;
}

TsStatus native_layout(CtLayout *out, const TsText *t, int32_t width, const TsFonts *fonts) {
    Capture c;
    c.out = out;
    c.hooks = ts_ct_shaper(&c.ct, fonts);
    memset(out, 0, sizeof(*out));
    out->boundary[0] = true;
    TsStatus status = ts_layout_shaped(&out->logical, t, width, ct_metrics(fonts),
                                       (TsShaper){&c, capture_prepare, capture_line});
    out->logical.shaper = (TsShaper){0};
    if (status == TS_OK && !visual_order(out, t)) return TS_INVALID;
    return status;
}
