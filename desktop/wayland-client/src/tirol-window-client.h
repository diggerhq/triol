/* SPDX-License-Identifier: Apache-2.0
 * libtirol-window: client helpers for tirol-window-v1 used by the AppKit
 * port (and by the X02 probe).  Protocol stubs themselves come from
 * wayland-scanner (tirol-window-v1-client-protocol.h).
 */
#ifndef TIROL_WINDOW_CLIENT_H
#define TIROL_WINDOW_CLIENT_H

#include <stdint.h>
#include <stdio.h>

#define TIROL_WINDOW_EXPORT __attribute__((visibility("default")))

struct tirol_rect { int32_t x, y, width, height; };

/* AppKit screen rects have a bottom-left origin; tirol-window-v1 uses a
 * top-left global origin.  The conversion is its own inverse. */
TIROL_WINDOW_EXPORT struct tirol_rect tirol_rect_from_appkit(struct tirol_rect r, int32_t screen_height);
TIROL_WINDOW_EXPORT struct tirol_rect tirol_rect_to_appkit(struct tirol_rect r, int32_t screen_height);

/* Writes "T0 UNSUPPORTED <launch> x02_<name>" (launch from TIROL_LAUNCH_ID,
 * default 1; name lowercased, non [0-9a-z_] mapped to '_', cut to fit the
 * 32-byte T0 limit).  Returns the number of bytes written, or -1. */
TIROL_WINDOW_EXPORT int tirol_window_report_unsupported(FILE *out, const char *request);

#endif
