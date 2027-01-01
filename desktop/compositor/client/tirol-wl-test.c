/* X01 test client: a plain libwayland-client program (wl_shm + xdg-shell).
 * It knows nothing about Tirol; the scene it draws is described in
 * ../vectors/scene.json, which check.py renders independently.
 *
 *  A  HiDPI toplevel: 200x150 logical, buffer scale = wl_output scale (2),
 *     XRGB8888 checkerboard of 20 px cells.
 *  B  legacy toplevel: 120x80 logical, buffer scale 1, ARGB8888
 *     premultiplied half-transparent fill with an opaque square.
 *  Update of A in one commit: one rectangle announced with
 *     wl_surface.damage_buffer, one with wl_surface.damage (surface units).
 *
 * Prints "TIROL CLIENT DONE" after the compositor's frame callback for the
 * update, then stays connected until stdin closes so a readback sees it.
 * Usage: tirol-wl-test SOCKET_PATH
 */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#include <wayland-client.h>
#include "xdg-shell-client-protocol.h"

#define DIE(...) do { fprintf(stderr, "TIROL CLIENT FAIL: " __VA_ARGS__); fputc('\n', stderr); exit(1); } while (0)

static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct xdg_wm_base *wm;
static struct wl_output *output;
static int32_t output_scale = 0;
static int have_argb, have_xrgb;

struct win {
    struct wl_surface *surface;
    struct xdg_surface *xdg;
    struct xdg_toplevel *top;
    struct wl_buffer *buffer;
    uint32_t *px;
    int w, h; /* buffer pixels */
    int configured;
};

static void reg_global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t ver) {
    (void)d;
    if (!strcmp(iface, "wl_compositor")) compositor = wl_registry_bind(r, name, &wl_compositor_interface, 4);
    else if (!strcmp(iface, "wl_shm")) shm = wl_registry_bind(r, name, &wl_shm_interface, 1);
    else if (!strcmp(iface, "xdg_wm_base")) wm = wl_registry_bind(r, name, &xdg_wm_base_interface, 1);
    else if (!strcmp(iface, "wl_output") && ver >= 2) output = wl_registry_bind(r, name, &wl_output_interface, 2);
}
static void reg_remove(void *d, struct wl_registry *r, uint32_t n) { (void)d; (void)r; (void)n; }
static const struct wl_registry_listener reg_l = { .global = reg_global, .global_remove = reg_remove };

static void shm_format(void *d, struct wl_shm *s, uint32_t f) {
    (void)d; (void)s;
    if (f == WL_SHM_FORMAT_ARGB8888) have_argb = 1;
    if (f == WL_SHM_FORMAT_XRGB8888) have_xrgb = 1;
}
static const struct wl_shm_listener shm_l = { .format = shm_format };

static void out_geometry(void *d, struct wl_output *o, int32_t x, int32_t y, int32_t pw, int32_t ph,
                         int32_t sp, const char *make, const char *model, int32_t t) {
    (void)d; (void)o; (void)x; (void)y; (void)pw; (void)ph; (void)sp; (void)t;
    printf("OUTPUT %s / %s\n", make, model);
}
static void out_mode(void *d, struct wl_output *o, uint32_t f, int32_t w, int32_t h, int32_t r) {
    (void)d; (void)o; (void)f; (void)r;
    printf("OUTPUT MODE %dx%d\n", w, h);
}
static void out_done(void *d, struct wl_output *o) { (void)d; (void)o; }
static void out_scale(void *d, struct wl_output *o, int32_t s) { (void)d; (void)o; output_scale = s; }
static const struct wl_output_listener out_l = { .geometry = out_geometry, .mode = out_mode, .done = out_done, .scale = out_scale };

static void wm_ping(void *d, struct xdg_wm_base *w, uint32_t serial) { (void)d; xdg_wm_base_pong(w, serial); }
static const struct xdg_wm_base_listener wm_l = { .ping = wm_ping };

static void xdg_configure(void *d, struct xdg_surface *x, uint32_t serial) {
    struct win *w = d;
    xdg_surface_ack_configure(x, serial);
    w->configured = 1;
}
static const struct xdg_surface_listener xdg_l = { .configure = xdg_configure };

static void top_configure(void *d, struct xdg_toplevel *t, int32_t w, int32_t h, struct wl_array *s) {
    (void)d; (void)t; (void)w; (void)h; (void)s;
}
static void top_close(void *d, struct xdg_toplevel *t) { (void)d; (void)t; }
static const struct xdg_toplevel_listener top_l = { .configure = top_configure, .close = top_close };

static int frame_done;
static void frame_cb(void *d, struct wl_callback *cb, uint32_t t) { (void)d; (void)t; frame_done = 1; wl_callback_destroy(cb); }
static const struct wl_callback_listener frame_l = { .done = frame_cb };

static void fill(struct win *w, int x, int y, int rw, int rh, uint32_t c) {
    for (int j = y; j < y + rh; j++)
        for (int i = x; i < x + rw; i++) w->px[j * w->w + i] = c;
}

static void make_buffer(struct win *w, uint32_t format) {
    int stride = w->w * 4, size = stride * w->h;
    int fd = memfd_create("tirol-wl-test", MFD_CLOEXEC);
    if (fd < 0 || ftruncate(fd, size) < 0) DIE("memfd");
    w->px = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (w->px == MAP_FAILED) DIE("mmap");
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, size);
    w->buffer = wl_shm_pool_create_buffer(pool, 0, w->w, w->h, stride, format);
    wl_shm_pool_destroy(pool);
    close(fd);
}

static void open_window(struct wl_display *dpy, struct win *w, const char *title) {
    w->surface = wl_compositor_create_surface(compositor);
    w->xdg = xdg_wm_base_get_xdg_surface(wm, w->surface);
    xdg_surface_add_listener(w->xdg, &xdg_l, w);
    w->top = xdg_surface_get_toplevel(w->xdg);
    xdg_toplevel_add_listener(w->top, &top_l, w);
    xdg_toplevel_set_title(w->top, title);
    wl_surface_commit(w->surface); /* initial commit, no buffer: asks for configure */
    while (!w->configured)
        if (wl_display_dispatch(dpy) < 0) DIE("dispatch while waiting for configure");
}

static void commit_and_wait(struct wl_display *dpy, struct win *w) {
    frame_done = 0;
    struct wl_callback *cb = wl_surface_frame(w->surface);
    wl_callback_add_listener(cb, &frame_l, NULL);
    wl_surface_commit(w->surface);
    while (!frame_done)
        if (wl_display_dispatch(dpy) < 0) DIE("dispatch while waiting for frame (error %d)", wl_display_get_error(dpy));
}

int main(int argc, char **argv) {
    if (argc != 2) DIE("usage: tirol-wl-test SOCKET_PATH");
    setvbuf(stdout, NULL, _IOLBF, 0);
    struct wl_display *dpy = wl_display_connect(argv[1]);
    if (!dpy) DIE("connect %s", argv[1]);
    struct wl_registry *reg = wl_display_get_registry(dpy);
    wl_registry_add_listener(reg, &reg_l, NULL);
    wl_display_roundtrip(dpy);
    if (!compositor || !shm || !wm || !output) DIE("missing globals");
    wl_shm_add_listener(shm, &shm_l, NULL);
    wl_output_add_listener(output, &out_l, NULL);
    xdg_wm_base_add_listener(wm, &wm_l, NULL);
    wl_display_roundtrip(dpy);
    if (!have_argb || !have_xrgb) DIE("wl_shm lacks argb8888/xrgb8888");
    if (output_scale < 1) DIE("no wl_output scale");
    printf("OUTPUT SCALE %d\n", output_scale);

    /* A: HiDPI-aware, buffer scale follows the output. */
    struct win a = { .w = 200 * output_scale, .h = 150 * output_scale };
    open_window(dpy, &a, "tirol-wl-test A");
    make_buffer(&a, WL_SHM_FORMAT_XRGB8888);
    for (int y = 0; y < a.h; y++)
        for (int x = 0; x < a.w; x++)
            a.px[y * a.w + x] = ((x / 20 + y / 20) % 2) ? 0x00e0e0e0 : 0x003060a0;
    wl_surface_set_buffer_scale(a.surface, output_scale);
    wl_surface_attach(a.surface, a.buffer, 0, 0);
    wl_surface_damage_buffer(a.surface, 0, 0, a.w, a.h);
    commit_and_wait(dpy, &a);
    printf("MAPPED A\n");

    /* B: legacy scale 1, translucent premultiplied ARGB. */
    struct win b = { .w = 120, .h = 80 };
    open_window(dpy, &b, "tirol-wl-test B");
    make_buffer(&b, WL_SHM_FORMAT_ARGB8888);
    fill(&b, 0, 0, b.w, b.h, 0x80800040);
    fill(&b, 10, 10, 20, 20, 0xfff0f0f0);
    wl_surface_attach(b.surface, b.buffer, 0, 0);
    wl_surface_damage(b.surface, 0, 0, b.w, b.h);
    commit_and_wait(dpy, &b);
    printf("MAPPED B\n");

    /* Update A: the same wl_buffer is re-attached after its release. */
    fill(&a, 40, 40, 120, 80, 0x00d0a000);
    fill(&a, 300, 200, 60, 60, 0x0000a070);
    wl_surface_attach(a.surface, a.buffer, 0, 0);
    wl_surface_damage_buffer(a.surface, 40, 40, 120, 80);
    wl_surface_damage(a.surface, 300 / output_scale, 200 / output_scale, 60 / output_scale, 60 / output_scale);
    commit_and_wait(dpy, &a);
    wl_display_roundtrip(dpy);
    printf("TIROL CLIENT DONE\n");

    char c;
    while (read(0, &c, 1) > 0) {}
    wl_display_disconnect(dpy);
    return 0;
}
