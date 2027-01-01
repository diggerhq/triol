// SPDX-License-Identifier: Apache-2.0
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <wayland-client.h>
#include "xdg-shell-client-protocol.h"

enum { W = 320, H = 200 };
static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct xdg_wm_base *shell;
static int configured, closed;

static void ping(void *data, struct xdg_wm_base *base, uint32_t serial)
{
    xdg_wm_base_pong(base, serial);
}

static void global(void *data, struct wl_registry *registry, uint32_t name,
                   const char *iface, uint32_t version)
{
    static const struct xdg_wm_base_listener events = { .ping = ping };
    if (!compositor && !strcmp(iface, "wl_compositor"))
        compositor = wl_registry_bind(registry, name, &wl_compositor_interface, 1);
    if (!shm && !strcmp(iface, "wl_shm"))
        shm = wl_registry_bind(registry, name, &wl_shm_interface, 1);
    if (!shell && !strcmp(iface, "xdg_wm_base")) {
        shell = wl_registry_bind(registry, name, &xdg_wm_base_interface, 1);
        if (shell)
            xdg_wm_base_add_listener(shell, &events, NULL);
    }
}

static void removed(void *data, struct wl_registry *registry, uint32_t name) {}

static void configure(void *data, struct xdg_surface *surface, uint32_t serial)
{
    xdg_surface_ack_configure(surface, serial);
    configured = 1;
}

static void resize(void *data, struct xdg_toplevel *top, int32_t w, int32_t h,
                   struct wl_array *states) {}

static void on_close(void *data, struct xdg_toplevel *top)
{
    closed = 1;
}

// Populate an unlinked file once. The compositor maps the same fd read-only.
// Reserve an extra word per row so the stride mutant stays within the pool.
static struct wl_buffer *pattern(int stride)
{
    char path[48];
    snprintf(path, sizeof path, "/tmp/tirol-wl-%d", (int)getpid());
    int fd = open(path, O_RDWR | O_CREAT | O_EXCL, 0600);
    if (fd < 0)
        return NULL;
    if (unlink(path) < 0)
        goto fail;
    for (unsigned y = 0; y < H; y++) {
        uint32_t row[W];
        for (unsigned x = 0; x < W; x++)
            row[x] = ((x & 255) << 16) | (y << 8) | ((x ^ y) & 255);
        if (write(fd, row, sizeof row) != sizeof row)
            goto fail;
    }
    static uint32_t padding[H] = {0};
    if (write(fd, padding, sizeof padding) != sizeof padding)
        goto fail;
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, (W + 1) * H * 4);
    close(fd);
    if (!pool)
        return NULL;
    struct wl_buffer *buffer = wl_shm_pool_create_buffer(
        pool, 0, W, H, stride, WL_SHM_FORMAT_XRGB8888);
    wl_shm_pool_destroy(pool);
    return buffer;
fail:
    close(fd);
    return NULL;
}

int main(int argc, char **argv)
{
    static const struct wl_registry_listener globals = { global, removed };
    static const struct xdg_surface_listener surface_events = { configure };
    static const struct xdg_toplevel_listener top_events = {
        .configure = resize, .close = on_close
    };
    int skip = argc == 2 && !strcmp(argv[1], "--skip-commit");
    int wrong = argc == 2 && !strcmp(argv[1], "--wrong-stride");
    struct wl_display *display = wl_display_connect(NULL);
    if (!display)
        return 2;
    struct wl_registry *registry = wl_display_get_registry(display);
    if (!registry || wl_registry_add_listener(registry, &globals, NULL) ||
        wl_display_roundtrip(display) < 0 || !compositor || !shm || !shell)
        return 3;
    struct wl_surface *surface = wl_compositor_create_surface(compositor);
    if (!surface)
        return 4;
    struct xdg_surface *role = xdg_wm_base_get_xdg_surface(shell, surface);
    if (!role || xdg_surface_add_listener(role, &surface_events, NULL))
        return 4;
    struct xdg_toplevel *top = xdg_surface_get_toplevel(role);
    if (!top || xdg_toplevel_add_listener(top, &top_events, NULL))
        return 4;
    if (!skip) {
        wl_surface_commit(surface);
        while (!configured && !closed)
            if (wl_display_dispatch(display) < 0)
                return 5;
        if (closed)
            return 0;
        struct wl_buffer *buffer = pattern(4 * (W + wrong));
        if (!buffer)
            return 6;
        wl_surface_attach(surface, buffer, 0, 0);
        wl_surface_damage(surface, 0, 0, W, H);
        wl_surface_commit(surface);
    }
    if (wl_display_roundtrip(display) < 0 || write(1, "sync\n", 5) != 5)
        return 7;
    while (!closed)
        if (wl_display_dispatch(display) < 0)
            return 8;
    wl_display_disconnect(display);
    return 0;
}
