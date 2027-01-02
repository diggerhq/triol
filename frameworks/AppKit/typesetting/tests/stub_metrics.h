// SPDX-License-Identifier: Apache-2.0
#ifndef TIROL_U04_2_STUB_METRICS_H
#define TIROL_U04_2_STUB_METRICS_H
#include "typesetting.h"
typedef struct { uint64_t advance_calls, line_calls; } StubMetrics;
TsMetrics stub_metrics(StubMetrics *); // resets the counters
#endif
