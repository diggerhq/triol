#import "Core.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

_Noreturn void U01Unsupported(const char *reason) {
    fprintf(stderr, "T0 UNSUPPORTED 0 %s\n", reason);
    exit(77);
}
BOOL U01Next(U01Input *event) {
    int v;
    int n = scanf("%d %lu %lf %lf", &v, &event->type, &event->screen.x, &event->screen.y);
    if (n == EOF) return NO;
    assert(n == 4 && v == 0);
    return YES;
}
NSRect U01ScreenFrame(void) { return (NSRect){{0,0},{12,8}}; }
NSUInteger cursor;
void U01SetCursor(NSUInteger shape) { cursor = shape; }

char pixels[8][12];
static char layer[8][12];
static id layerView;
static struct {
    NSPoint origin;
    NSRect clip;
    char (*buffer)[12];
} ctx;
NSRect lastDamage;
unsigned presents;
void *U01Begin(NSPoint origin, NSRect clip, id owner) {
    assert(!ctx.buffer);
    ctx.origin = origin;
    ctx.clip = clip;
    ctx.buffer = pixels;
    if (owner) {
        assert(!layerView || layerView == owner);
        layerView = owner;
        ctx.buffer = layer;
        memset(layer, 0, sizeof layer);
    }
    return &ctx;
}
static BOOL inside(int x, int y) {
    NSRect r = ctx.clip;
    return x >= r.origin.x && y >= r.origin.y &&
           x < r.origin.x+r.size.width && y < r.origin.y+r.size.height;
}
void fill(void *port, NSRect rect, char color) {
    assert(port == &ctx && ctx.buffer);
    for (int y = 0; y < 8; y++)
        for (int x = 0; x < 12; x++) {
            double dx = x - ctx.origin.x - rect.origin.x;
            double dy = y - ctx.origin.y - rect.origin.y;
            if (inside(x,y) && dx >= 0 && dy >= 0 &&
                dx < rect.size.width && dy < rect.size.height)
                ctx.buffer[y][x] = color;
        }
}
void U01End(void *port) {
    assert(port == &ctx);
    if (ctx.buffer == layer)
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 12; x++)
                if (inside(x,y) && layer[y][x]) pixels[y][x] = layer[y][x];
    ctx.buffer = NULL;
}
void U01DropLayer(id owner) { assert(owner == layerView); layerView = nil; }
void U01Present(NSRect damage) { lastDamage = damage; presents++; }
void U01Clear(NSRect damage) {
    ctx.clip = damage;
    for (int y = 0; y < 8; y++)
        for (int x = 0; x < 12; x++)
            if (inside(x,y)) pixels[y][x] = 0;
}
