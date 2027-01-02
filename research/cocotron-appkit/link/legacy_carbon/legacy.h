// SPDX-License-Identifier: Apache-2.0
#include <stdint.h>
#include <time.h>

// Whole seconds containing the instant. Convert the integral part first
// to avoid rounding a value just before midnight into the next day.
static inline int legacy_date(double cf, int64_t *out)
{
    const int64_t epoch = 3061152000LL;
    if (!out || !(cf >= -0x1p63 && cf < 0x1p63))
        return -50;
    int64_t seconds = (int64_t)cf;
    if (seconds > INT64_MAX - epoch)
        return -50;
    seconds -= cf < (double)seconds;
    // LongDateTime records local civil time. Use the offset at the
    // requested instant, including any daylight saving adjustment.
    time_t unix_time = seconds + 978307200LL;
    struct tm local;
    int64_t converted;
    if (!localtime_r(&unix_time, &local) ||
        __builtin_add_overflow(seconds + epoch, local.tm_gmtoff, &converted))
        return -50;
    *out = converted;
    return 0;
}

// Unknown codes have no comment. WebKit then uses CFErrorCopyDescription.
static inline const char *legacy_comment(int32_t status)
{
    switch (status) {
    case 0: return "No error";
    case -34: return "Disk full";
    case -36: return "Input/output error";
    case -43: return "File not found";
    case -50: return "Invalid parameter";
    case -54: return "Permission denied";
    case -108: return "Out of memory";
    case -2505: return "Invalid text services document";
    case -2528: return "Document property not found";
    case -2529: return "Document property buffer too small";
    case -9800: return "TLS protocol error";
    case -9801: return "TLS negotiation failed";
    case -9802: return "Fatal TLS alert";
    case -9803: return "TLS operation would block";
    case -9805: return "TLS connection closed gracefully";
    case -9806: return "TLS connection aborted";
    case -9807: return "Invalid certificate chain";
    case -9812: return "Unknown certificate root";
    case -9813: return "Certificate has no root";
    case -9814: return "Certificate expired";
    case -9815: return "Certificate not yet valid";
    case -9816: return "TLS connection closed without notice";
    case -9843: return "Certificate hostname mismatch";
    default: return "";
    }
}
