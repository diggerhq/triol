#pragma once

// C05 one-shot display. Caller supplies top-down little-endian XRGB8888,
// including the available byte count and the byte distance between rows.
// Returns zero after commit and compositor acknowledgement. Keep the socket
// live until guest exit so the harness can inspect the mapped surface.
int tirol_present_xrgb(const void *pixels, unsigned long bytes,
                       unsigned width, unsigned height,
                       unsigned long stride, unsigned scale);
