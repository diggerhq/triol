// SPDX-License-Identifier: Apache-2.0
#pragma once
typedef struct LeafCanvas LeafCanvas;
typedef struct { unsigned char r, g, b, a; } LeafColor;
typedef struct { int width, ascent, descent; } LeafMetrics;

LeafCanvas *leaf_create(int width, int height);
void leaf_free(LeafCanvas *canvas);
const unsigned char *leaf_pixels(const LeafCanvas *canvas);
void leaf_fill(LeafCanvas *canvas, int x, int y, int right, int bottom, LeafColor color);
// A null color measures without modifying any pixels.
int leaf_run(LeafCanvas *canvas, const char *path, int size,
             const unsigned *text, int count, int x, int baseline,
             const LeafColor *color, LeafMetrics *result);
#ifdef __APPLE__
int leaf_display(const LeafCanvas *canvas, double x, double y);
#endif
