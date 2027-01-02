#include "launcher.h"

// These private APIs have no error result. Link this object only in the
// launcher profile. An unavailable display must not look like a valid policy.
static struct tirol_launcher request(unsigned op, unsigned value) {
    struct tirol_launcher state;
    if (tirol_launcher_request(&state, op, value, 0)) __builtin_trap();
    return state;
}

void CoreDockGetOrientationAndPinning(int *orientation, int *pinning) {
    struct tirol_launcher state = request(TIROL_QUERY, 0);
    if (orientation) *orientation = state.orientation;
    if (pinning) *pinning = state.pinning;
}

_Bool CoreDockGetAutoHideEnabled(void) {
    return request(TIROL_QUERY, 0).auto_hide;
}

void CoreDockSetAutoHideEnabled(_Bool on) {
    (void)request(TIROL_AUTO_HIDE, on);
}
