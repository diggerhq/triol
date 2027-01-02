// SPDX-License-Identifier: Apache-2.0
// Exercise the pinned Darling selection rules and host ICU independently of Swift.
#include <assert.h>
#include "NSMeasurementFormatterRules.h"

static void check(UAMeasureFormat *formatter, double value, const char *expected) {
    UChar result[64];
    UErrorCode status = U_ZERO_ERROR;
    int length = uameasfmt_format(formatter, value, UAMEASUNIT_DURATION_MILLISECOND,
                                   result, 64, &status);
    assert(U_SUCCESS(status) && length == (int)strlen(expected));
    for (int i = 0; i < length; ++i)
        assert(result[i] == (unsigned char)expected[i]);
}

int main(void) {
    const char *duration = "NSUnitDuration";
    int matches = 0;
    for (size_t i = 0; i < NSMF_UNIT_COUNT; ++i) {
        if (!strcmp(NSMFUnits[i].className, duration) && !strcmp(NSMFUnits[i].name, "milliseconds")) {
            assert(NSMFUnits[i].unit == UAMEASUNIT_DURATION_MILLISECOND);
            ++matches;
        }
    }
    assert(matches == 1);
    assert(!NSMFPreferredUnit(duration, "US"));
    assert(!NSMFUSNamesake("milliseconds"));
    assert(!strcmp(NSMFNaturalUnit(duration, "milliseconds", 1.001), "milliseconds"));
    assert(!strcmp(NSMFNaturalUnit("NSUnitLength", "meters", 12000), "kilometers"));
    UErrorCode status = U_ZERO_ERROR;
    UAMeasureFormat *formatter = uameasfmt_open("en_US", NSMFWidth(2), NULL, &status);
    assert(U_SUCCESS(status) && formatter);
    check(formatter, 1, "1 ms");
    check(formatter, 1000, "1,000 ms");
    check(formatter, 1001, "1,001 ms");
    uameasfmt_close(formatter);
    puts("Darling duration rules and en_US ICU millisecond strings passed");
}
