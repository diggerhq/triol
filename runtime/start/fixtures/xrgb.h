#pragma once

// C05 one-shot display. Caller supplies top-down little-endian XRGB8888,
// including the available byte count and the byte distance between rows.
// Returns zero after commit and compositor acknowledgement. Keep the socket
// live until guest exit so the harness can inspect the mapped surface.
// Compile with C05_REPEAT for two sequential same-size, same-scale frames
// on a repeat kernel. Single caller only. Invalid input returns 57 without
// consuming a frame. A third submission or retry after transport failure returns 59.
int tirol_present_xrgb(const void *pixels, unsigned long bytes,
                       unsigned width, unsigned height,
                       unsigned long stride, unsigned scale);
