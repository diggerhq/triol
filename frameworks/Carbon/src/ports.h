/* Interfaces between Carbon (in the app process) and the desktop input
 * server (X04 injection feeding U01's focus and dispatch). Both sides are
 * declared here; tests/server.c stubs the server side until X04 and U01
 * land with real bindings. All calls are single-threaded: the server calls
 * back into Carbon only from the app's event-loop thread. */
#ifndef TIROL_CARBON_PORTS_H
#define TIROL_CARBON_PORTS_H

#include <stdint.h>

/* Server side, called by Carbon. */
enum { TIROL_HK_OK = 0, TIROL_HK_EXISTS = -1, TIROL_HK_FULL = -2 };
/* Claim a system-wide chord: macOS virtual key code and Carbon modifiers
 * (cmd, shift, option, control only). token identifies the registration to
 * this process; the server echoes it back on delivery. */
int tirol_hotkey_server_register(uint32_t key_code, uint32_t carbon_mods, uint64_t token);
void tirol_hotkey_server_unregister(uint64_t token);
/* X04 keyboard layouts: 0 U.S., 1 German, 2 Japanese (ABC). */
int tirol_input_layout_current(void);
int tirol_input_layout_select(int layout);
/* Runtime trap: emit `T0 UNSUPPORTED <launch> <what>`, what [0-9a-z_]{1,32}. */
void tirol_unsupported(const char *what);

/* Carbon side, called by the server. */
void tirol_carbon_hotkey_event(uint64_t token, int pressed);
/* NSEvent modifierFlags of the latest keyboard event (any window). */
void tirol_carbon_modifier_flags(uint64_t ns_flags);
/* Pure helper for the server's chord match: NSEvent modifierFlags to the
 * Carbon bits a hot key registers (cmd, shift, option, control; caps lock,
 * keypad, function and device-dependent bits are ignored). */
uint32_t tirol_carbon_hotkey_mods(uint64_t ns_flags);

#endif
