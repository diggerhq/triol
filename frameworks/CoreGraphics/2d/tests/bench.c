/* Q01 fill-rate measurement on fixed scenes. Original code (Q01).
 *
 *   bench OUT.json [--no-draw]
 *
 * Every workload draws on a 512x512 premultiplied RGBA8 bitmap context through
 * the public CG API only. Fill rate is canvas pixels per second
 * (512*512*frames / seconds), so every workload reports on the same scale.
 * A guard checks that the work was actually done. Each frame must be
 * byte-identical to the first. The single-circle and rect workloads must
 * cover their analytic area: pi*r^2 and W*H, within 0.5%.
 * --no-draw skips the draw calls. That is the negative control, and the
 * guard must reject it (exit 1). */
#define _POSIX_C_SOURCE 199309L
#include <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

enum { W = 512, H = 512 };
static int no_draw;

static void w_rect(CGContextRef c) {
    CGContextSetRGBFillColor(c, 0.2, 0.4, 0.8, 1);
    CGContextFillRect(c, CGRectMake(0, 0, W, H));
}
static void w_circle(CGContextRef c) {
    CGContextSetRGBFillColor(c, 0.8, 0.2, 0.1, 1);
    CGContextFillEllipseInRect(c, CGRectMake(56, 56, 400, 400));
}
static void w_star(CGContextRef c) {
    CGContextSetRGBFillColor(c, 0.9, 0.5, 0, 0.8);
    for (int i = 0; i < 5; i++) {
        double a = M_PI / 2 + i * 4 * M_PI / 5;
        CGFloat x = 256 + 240 * cos(a), y = 256 + 240 * sin(a);
        if (i) CGContextAddLineToPoint(c, x, y); else CGContextMoveToPoint(c, x, y);
    }
    CGContextClosePath(c);
    CGContextEOFillPath(c);
}
static void w_circles(CGContextRef c) { /* 64 overlapping half-alpha circles */
    for (int i = 0; i < 64; i++) {
        CGContextSetRGBFillColor(c, (i % 4) / 3.0, (i % 3) / 2.0, (i % 5) / 4.0, 0.5);
        CGContextFillEllipseInRect(c, CGRectMake((i % 8) * 56, (i / 8) * 56, 120, 120));
    }
}
static void w_gradient(CGContextRef c) {
    CGFloat comp[] = {1, 0, 0, 1, 0, 0, 1, 1};
    CGFloat loc[] = {0, 1};
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGGradientRef g = CGGradientCreateWithColorComponents(rgb, comp, loc, 2);
    CGContextDrawLinearGradient(c, g, CGPointMake(0, 0), CGPointMake(W, H), 3);
    CGGradientRelease(g);
    CGColorSpaceRelease(rgb);
}

static const struct { const char *name; void (*fn)(CGContextRef); double area; } work[] = {
    {"rect_opaque", w_rect, (double)W * H},
    {"circle_aa", w_circle, M_PI * 200 * 200},
    {"star_evenodd_alpha", w_star, 0},
    {"circles64_alpha", w_circles, 0},
    {"linear_gradient", w_gradient, 0},
};

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

static void frame(CGContextRef c, unsigned char *buf, void (*fn)(CGContextRef)) {
    memset(buf, 0, (size_t)W * H * 4);
    if (!no_draw) fn(c);
}

int main(int argc, char **argv) {
    if (argc < 2) { fprintf(stderr, "usage: bench OUT.json [--no-draw]\n"); return 2; }
    no_draw = argc > 2 && !strcmp(argv[2], "--no-draw");
    unsigned char *buf = calloc((size_t)W * H, 4), *first = malloc((size_t)W * H * 4);
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    CGContextRef c = CGBitmapContextCreate(buf, W, H, 8, W * 4, rgb, kCGImageAlphaPremultipliedLast);
    FILE *o = fopen(argv[1], "w");
    if (!c || !o || !buf || !first) { fprintf(stderr, "bench: setup failed\n"); return 2; }
    fprintf(o, "{\"v\":0,\"canvas\":[%d,%d],\"unit\":\"canvas Mpix/s = %d*%d*frames/s/1e6\",\"workloads\":[", W, H, W, H);
    int bad = 0;
    for (size_t k = 0; k < sizeof work / sizeof work[0]; k++) {
        frame(c, buf, work[k].fn);
        memcpy(first, buf, (size_t)W * H * 4);
        double cov = 0;
        for (size_t i = 0; i < (size_t)W * H; i++) cov += buf[i * 4 + 3] / 255.0;
        int ok = cov > 0;
        if (work[k].area > 0) ok = ok && cov > work[k].area * 0.995 && cov < work[k].area * 1.005;
        /* run for at least 0.3 s and at least 5 frames */
        int frames = 0, same = 1;
        double t0 = now(), t;
        do {
            frame(c, buf, work[k].fn);
            same &= !memcmp(buf, first, (size_t)W * H * 4);
            frames++;
        } while ((t = now() - t0) < 0.3 || frames < 5);
        ok = ok && same;
        bad |= !ok;
        double mpix = (double)W * H * frames / t / 1e6;
        printf("bench: %-20s %8.1f canvas Mpix/s  %7.3f ms/frame  coverage %.0f px  %s\n",
               work[k].name, mpix, t / frames * 1e3, cov, ok ? "ok" : "GUARD FAIL");
        fprintf(o, "%s{\"name\":\"%s\",\"frames\":%d,\"seconds\":%.4f,\"mpix_per_s\":%.2f,\"ms_per_frame\":%.4f,"
                   "\"coverage_px\":%.1f,\"expected_area_px\":%.1f,\"deterministic\":%s,\"guard\":\"%s\"}",
                k ? "," : "", work[k].name, frames, t, mpix, t / frames * 1e3, cov, work[k].area,
                same ? "true" : "false", ok ? "pass" : "fail");
    }
    fprintf(o, "],\"guard\":\"%s\"}\n", bad ? "fail" : "pass");
    fclose(o);
    CGContextRelease(c);
    CGColorSpaceRelease(rgb);
    free(buf);
    free(first);
    return bad;
}
