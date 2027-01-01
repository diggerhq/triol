/* SPDX-License-Identifier: Apache-2.0
 * X02 probe: a libwayland client that replays a tirol-window script (the
 * window script of the AppKit probe app, lowered by tools/script_lines.py)
 * with one Wayland connection per app, and prints what the client observes
 * at each checkpoint.  tools/capture_to_ax.py turns that into E03 AX trees.
 *
 *     probe SCRIPT.txt            (WAYLAND_DISPLAY / XDG_RUNTIME_DIR select
 *                                  the compositor)
 *
 * Output lines (stdout):
 *   CHECKPOINT <name>
 *   ACTIVE <app|->
 *   MENUBAR <owner app|-> <visible>
 *   WIN <name> <number> <layer> <x> <y> <w> <h> <key> <main> <fullscreen> <sheet_of|-> <title>
 *   END
 *   T0 UNSUPPORTED <launch> x02_<request>      (from libtirol-window)
 * Errors go to stderr as "PROBE ERROR ..." with exit status 1.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/mman.h>

#include <wayland-client.h>
#include "xdg-shell-client-protocol.h"
#include "tirol-window-v1-client-protocol.h"
#include "tirol-window-client.h"

#define MAX_APPS 8
#define MAX_WINS 32
#define MAX_LIST 64

struct app {
	char id[16];
	struct wl_display *display;
	struct wl_compositor *compositor;
	struct wl_shm *shm;
	struct xdg_wm_base *wm;
	struct tirol_window_manager_v1 *manager;
	struct tirol_menu_v1 *menu;
	uint32_t menu_ids, menu_top;
	int active, owner, visible, have_menu;
};

struct win {
	char name[32];
	char title[128];
	struct app *app;
	struct wl_surface *surface;
	struct xdg_surface *xdg;
	struct xdg_toplevel *toplevel;
	struct tirol_window_v1 *tw;
	struct wl_buffer *buffer;
	uint32_t number;
	int configured;
	int32_t frame[4];
	int key, main, onscreen, fullscreen;
	struct win *sheet_of;
};

struct entry {
	uint32_t number;
	int32_t layer, x, y, w, h;
	uint32_t onscreen;
};

static struct app apps[MAX_APPS];
static int napps;
static struct win wins[MAX_WINS];
static int nwins;
static struct entry list[MAX_LIST];
static int nlist, list_done;
static int lineno;

static void
die(const char *fmt, ...)
{
	va_list ap;

	fprintf(stderr, "PROBE ERROR line %d: ", lineno);
	va_start(ap, fmt);
	vfprintf(stderr, fmt, ap);
	va_end(ap);
	fputc('\n', stderr);
	exit(1);
}

static struct app *
find_app(const char *id)
{
	for (int i = 0; i < napps; i++)
		if (!strcmp(apps[i].id, id))
			return &apps[i];
	die("unknown app %s", id);
	return NULL;
}

static struct win *
find_win(const char *name)
{
	for (int i = 0; i < nwins; i++)
		if (!strcmp(wins[i].name, name))
			return &wins[i];
	die("unknown window %s", name);
	return NULL;
}

/* ---- listeners ------------------------------------------------------- */

static void
wm_ping(void *data, struct xdg_wm_base *wm, uint32_t serial)
{
	(void)data;
	xdg_wm_base_pong(wm, serial);
}
static const struct xdg_wm_base_listener wm_listener = { wm_ping };

static void
mgr_activation(void *data, struct tirol_window_manager_v1 *m, uint32_t active)
{
	(void)m;
	((struct app *)data)->active = (int)active;
}
static void
mgr_menu_bar(void *data, struct tirol_window_manager_v1 *m, uint32_t owner, uint32_t visible)
{
	struct app *a = data;
	(void)m;
	a->owner = (int)owner;
	a->visible = (int)visible;
}
static void
mgr_unsupported(void *data, struct tirol_window_manager_v1 *m, const char *name)
{
	(void)data; (void)m;
	tirol_window_report_unsupported(stdout, name);
}
static const struct tirol_window_manager_v1_listener mgr_listener = {
	mgr_activation, mgr_menu_bar, mgr_unsupported,
};

static void
registry_global(void *data, struct wl_registry *r, uint32_t name,
		const char *iface, uint32_t version)
{
	struct app *a = data;
	(void)version;
	if (!strcmp(iface, wl_compositor_interface.name))
		a->compositor = wl_registry_bind(r, name, &wl_compositor_interface, 4);
	else if (!strcmp(iface, wl_shm_interface.name))
		a->shm = wl_registry_bind(r, name, &wl_shm_interface, 1);
	else if (!strcmp(iface, xdg_wm_base_interface.name)) {
		a->wm = wl_registry_bind(r, name, &xdg_wm_base_interface, 1);
		xdg_wm_base_add_listener(a->wm, &wm_listener, a);
	} else if (!strcmp(iface, tirol_window_manager_v1_interface.name)) {
		a->manager = wl_registry_bind(r, name, &tirol_window_manager_v1_interface, 1);
		tirol_window_manager_v1_add_listener(a->manager, &mgr_listener, a);
	}
}
static void
registry_remove(void *data, struct wl_registry *r, uint32_t name)
{
	(void)data; (void)r; (void)name;
}
static const struct wl_registry_listener registry_listener = { registry_global, registry_remove };

static void
xdg_configure(void *data, struct xdg_surface *xs, uint32_t serial)
{
	struct win *w = data;
	xdg_surface_ack_configure(xs, serial);
	w->configured = 1;
}
static const struct xdg_surface_listener xdg_listener = { xdg_configure };

static void
top_configure(void *d, struct xdg_toplevel *t, int32_t w, int32_t h, struct wl_array *s)
{
	(void)d; (void)t; (void)w; (void)h; (void)s;
}
static void
top_close(void *d, struct xdg_toplevel *t)
{
	(void)d; (void)t;
}
static const struct xdg_toplevel_listener top_listener = { top_configure, top_close };

static void
tw_number(void *data, struct tirol_window_v1 *t, uint32_t number)
{
	(void)t;
	((struct win *)data)->number = number;
}
static void
tw_frame(void *data, struct tirol_window_v1 *t, int32_t x, int32_t y, int32_t w, int32_t h)
{
	struct win *win = data;
	(void)t;
	win->frame[0] = x; win->frame[1] = y; win->frame[2] = w; win->frame[3] = h;
}
static void
tw_state(void *data, struct tirol_window_v1 *t, uint32_t key, uint32_t main,
	 uint32_t onscreen, uint32_t fullscreen)
{
	struct win *w = data;
	(void)t;
	w->key = (int)key; w->main = (int)main;
	w->onscreen = (int)onscreen; w->fullscreen = (int)fullscreen;
}
static const struct tirol_window_v1_listener tw_listener = { tw_number, tw_frame, tw_state };

static void
list_entry(void *data, struct tirol_window_list_v1 *l, uint32_t number, int32_t pid,
	   int32_t layer, int32_t x, int32_t y, int32_t w, int32_t h, uint32_t onscreen,
	   const char *title)
{
	(void)data; (void)l; (void)pid; (void)title;
	if (nlist == MAX_LIST)
		die("window list overflow");
	list[nlist++] = (struct entry){ number, layer, x, y, w, h, onscreen };
}
static void
list_done_ev(void *data, struct tirol_window_list_v1 *l)
{
	(void)data;
	tirol_window_list_v1_destroy(l);
	list_done = 1;
}
static const struct tirol_window_list_v1_listener list_listener = { list_entry, list_done_ev };

/* ---- helpers --------------------------------------------------------- */

static void
sync_all(struct app *first)
{
	if (first && wl_display_roundtrip(first->display) < 0)
		die("roundtrip failed for %s: %s", first->id, strerror(wl_display_get_error(first->display)));
	for (int i = 0; i < napps; i++)
		if (wl_display_roundtrip(apps[i].display) < 0)
			die("roundtrip failed for %s: %s", apps[i].id,
			    strerror(wl_display_get_error(apps[i].display)));
	/* a second pass delivers events caused by later apps' requests */
	for (int i = 0; i < napps; i++)
		if (wl_display_roundtrip(apps[i].display) < 0)
			die("roundtrip failed for %s", apps[i].id);
}

static int
anon_file(size_t size)
{
	int fd;
#ifdef __APPLE__
	char name[64];
	snprintf(name, sizeof name, "/x02-probe-%d", (int)getpid());
	fd = shm_open(name, O_RDWR | O_CREAT | O_EXCL, 0600);
	if (fd >= 0)
		shm_unlink(name);
#else
	fd = memfd_create("x02-probe", MFD_CLOEXEC);
#endif
	if (fd < 0 || ftruncate(fd, (off_t)size) < 0)
		die("anon file: %s", strerror(errno));
	return fd;
}

static struct wl_buffer *
make_buffer(struct app *a, int w, int h)
{
	size_t size = (size_t)w * 4 * (size_t)h;
	int fd = anon_file(size);
	struct wl_shm_pool *pool = wl_shm_create_pool(a->shm, fd, (int32_t)size);
	struct wl_buffer *b = wl_shm_pool_create_buffer(pool, 0, w, h, w * 4, WL_SHM_FORMAT_ARGB8888);
	wl_shm_pool_destroy(pool);
	close(fd);
	return b;
}

static struct win *
new_window(struct app *a, const char *name, const char *title)
{
	struct win *w;

	if (nwins == MAX_WINS)
		die("too many windows");
	w = &wins[nwins++];
	memset(w, 0, sizeof *w);
	snprintf(w->name, sizeof w->name, "%s", name);
	snprintf(w->title, sizeof w->title, "%s", title);
	w->app = a;
	w->surface = wl_compositor_create_surface(a->compositor);
	w->xdg = xdg_wm_base_get_xdg_surface(a->wm, w->surface);
	xdg_surface_add_listener(w->xdg, &xdg_listener, w);
	w->toplevel = xdg_surface_get_toplevel(w->xdg);
	xdg_toplevel_add_listener(w->toplevel, &top_listener, w);
	xdg_toplevel_set_title(w->toplevel, title);
	w->tw = tirol_window_manager_v1_get_window(a->manager, w->toplevel);
	tirol_window_v1_add_listener(w->tw, &tw_listener, w);
	return w;
}

/* Initial commit, wait for configure, attach a buffer: the window maps. */
static void
map_window(struct win *w, int width, int height)
{
	wl_surface_commit(w->surface);
	if (wl_display_roundtrip(w->app->display) < 0 || !w->configured)
		die("%s: no initial configure", w->name);
	w->buffer = make_buffer(w->app, width, height);
	wl_surface_attach(w->surface, w->buffer, 0, 0);
	wl_surface_damage_buffer(w->surface, 0, 0, width, height);
	wl_surface_commit(w->surface);
}

static void
checkpoint(const char *name)
{
	struct app *owner = NULL, *active = NULL;
	int visible = -1;

	nlist = 0;
	list_done = 0;
	tirol_window_list_v1_add_listener(
		tirol_window_manager_v1_get_window_list(apps[0].manager), &list_listener, NULL);
	if (wl_display_roundtrip(apps[0].display) < 0 || !list_done)
		die("window list not completed");

	for (int i = 0; i < napps; i++) {
		if (apps[i].active) {
			if (active)
				die("two active apps: %s %s", active->id, apps[i].id);
			active = &apps[i];
		}
		if (apps[i].owner) {
			if (owner)
				die("two menu bar owners: %s %s", owner->id, apps[i].id);
			owner = &apps[i];
		}
		if (visible < 0)
			visible = apps[i].visible;
		else if (visible != apps[i].visible)
			die("apps disagree on menu bar visibility");
	}
	printf("CHECKPOINT %s\nACTIVE %s\nMENUBAR %s %d\n", name, active ? active->id : "-",
	       owner ? owner->id : "-", visible < 0 ? 0 : visible);
	for (int i = 0; i < nlist; i++) {
		struct entry *e = &list[i];
		struct win *w = NULL;

		for (int j = 0; j < nwins; j++)
			if (wins[j].number == e->number)
				w = &wins[j];
		if (!w)
			die("window list names unknown window %u", e->number);
		if ((int)e->onscreen != w->onscreen)
			die("%s: list onscreen %u but state onscreen %d", w->name, e->onscreen, w->onscreen);
		if (e->x != w->frame[0] || e->y != w->frame[1] || e->w != w->frame[2] || e->h != w->frame[3])
			die("%s: list frame differs from frame event", w->name);
		if (!e->onscreen)
			continue;
		printf("WIN %s %u %d %d %d %d %d %d %d %d %s %s\n", w->name, w->number, e->layer,
		       e->x, e->y, e->w, e->h, w->key, w->main, w->fullscreen,
		       w->sheet_of ? w->sheet_of->name : "-", w->title);
	}
	printf("END\n");
	fflush(stdout);
}

static void
connect_app(struct app *a)
{
	a->display = wl_display_connect(NULL);
	if (!a->display)
		die("cannot connect: %s", strerror(errno));
	wl_registry_add_listener(wl_display_get_registry(a->display), &registry_listener, a);
	if (wl_display_roundtrip(a->display) < 0)
		die("registry roundtrip failed");
	if (!a->compositor || !a->shm || !a->wm || !a->manager)
		die("%s: missing globals", a->id);
}

/* ---- script ---------------------------------------------------------- */

static int
nfields(char *line, char **f, int max)
{
	/* split max-1 words; the rest of the line is field max-1 (free text) */
	int n = 0;
	char *p = line;

	while (n < max - 1) {
		while (*p == ' ')
			p++;
		if (!*p)
			return n;
		f[n++] = p;
		p = strchr(p, ' ');
		if (!p)
			return n;
		*p++ = 0;
	}
	while (*p == ' ')
		p++;
	if (*p)
		f[n++] = p;
	return n;
}

static uint32_t
policy_value(const char *p)
{
	if (!strcmp(p, "regular")) return TIROL_WINDOW_MANAGER_V1_ACTIVATION_POLICY_REGULAR;
	if (!strcmp(p, "accessory")) return TIROL_WINDOW_MANAGER_V1_ACTIVATION_POLICY_ACCESSORY;
	if (!strcmp(p, "prohibited")) return TIROL_WINDOW_MANAGER_V1_ACTIVATION_POLICY_PROHIBITED;
	die("bad policy %s", p);
	return 0;
}

static void
finish_setup(void)
{
	static int done;
	if (done)
		return;
	done = 1;
	for (int i = 0; i < napps; i++) {
		struct app *a = &apps[i];
		if (a->have_menu) {
			tirol_menu_v1_commit(a->menu);
			tirol_window_manager_v1_set_menu(a->manager, a->menu);
		}
	}
	sync_all(NULL);
}

int
main(int argc, char **argv)
{
	char line[512];
	FILE *f;

	if (argc != 2) {
		fprintf(stderr, "usage: probe SCRIPT.txt\n");
		return 2;
	}
	f = fopen(argv[1], "r");
	if (!f)
		die("cannot open %s", argv[1]);
	setvbuf(stdout, NULL, _IOLBF, 0);

	while (fgets(line, sizeof line, f)) {
		char *a[12];
		int n;

		lineno++;
		line[strcspn(line, "\n")] = 0;
		{
			/* the last field of these ops is free text (a title) */
			size_t k = strcspn(line, " ");
			int max = 12;
			if (!strncmp(line, "map", k) && k == 3) max = 11;
			else if (!strncmp(line, "sheet", k) && k == 5) max = 7;
			else if ((!strncmp(line, "menu", k) || !strncmp(line, "item", k)) && k == 4) max = 3;
			n = nfields(line, a, max);
		}
		if (n == 0)
			continue;
#define NEED(k) do { if (n < (k)) die("%s: expected %d fields", a[0], (k)); } while (0)
		if (!strcmp(a[0], "app")) {
			struct app *p;
			NEED(3);
			if (napps == MAX_APPS)
				die("too many apps");
			p = &apps[napps++];
			snprintf(p->id, sizeof p->id, "%s", a[1]);
			connect_app(p);
			if (strcmp(a[2], "regular"))
				tirol_window_manager_v1_set_activation_policy(p->manager, policy_value(a[2]));
			continue;
		}
		if (!strcmp(a[0], "menu") || !strcmp(a[0], "item")) {
			/* free text title: re-split with 3 fields */
			struct app *p;
			NEED(3);
			p = find_app(a[1]);
			if (!p->menu) {
				p->menu = tirol_window_manager_v1_create_menu(p->manager);
				p->have_menu = 1;
			}
			p->menu_ids++;
			if (a[0][0] == 'm')
				p->menu_top = p->menu_ids;
			else if (!p->menu_top)
				die("item before menu");
			tirol_menu_v1_add_item(p->menu, p->menu_ids, a[0][0] == 'm' ? 0 : p->menu_top,
					       a[2], "", 0, 0);
			continue;
		}
		finish_setup();

		if (!strcmp(a[0], "map")) {
			struct win *w;
			NEED(11);
			w = new_window(find_app(a[1]), a[2], a[10]);
			tirol_window_v1_set_position(w->tw, atoi(a[3]), atoi(a[4]));
			if (atoi(a[7]))
				tirol_window_v1_set_level(w->tw, atoi(a[7]));
			if (atoi(a[8]))
				tirol_window_v1_set_flags(w->tw, (uint32_t)atoi(a[8]));
			tirol_window_v1_set_content_inset(w->tw, atoi(a[9]));
			map_window(w, atoi(a[5]), atoi(a[6]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "sheet")) {
			struct win *w, *parent;
			NEED(7);
			parent = find_win(a[3]);
			w = new_window(find_app(a[1]), a[2], a[6]);
			tirol_window_v1_begin_sheet(w->tw, parent->tw);
			w->sheet_of = parent;
			map_window(w, atoi(a[4]), atoi(a[5]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "end_sheet")) {
			struct win *w;
			NEED(2);
			w = find_win(a[1]);
			tirol_window_v1_end_sheet(w->tw);
			w->sheet_of = NULL;
			sync_all(w->app);
		} else if (!strcmp(a[0], "level")) {
			struct win *w;
			NEED(3);
			w = find_win(a[1]);
			tirol_window_v1_set_level(w->tw, atoi(a[2]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "flags")) {
			struct win *w;
			NEED(3);
			w = find_win(a[1]);
			tirol_window_v1_set_flags(w->tw, (uint32_t)atoi(a[2]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "pos")) {
			struct win *w;
			NEED(4);
			w = find_win(a[1]);
			tirol_window_v1_set_position(w->tw, atoi(a[2]), atoi(a[3]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "order")) {
			struct win *w;
			uint32_t mode = 0;
			NEED(4);
			w = find_win(a[1]);
			if (!strcmp(a[2], "above"))
				mode = TIROL_WINDOW_V1_ORDER_ABOVE;
			else if (!strcmp(a[2], "below"))
				mode = TIROL_WINDOW_V1_ORDER_BELOW;
			else if (!strcmp(a[2], "out"))
				mode = TIROL_WINDOW_V1_ORDER_OUT;
			else
				die("bad order mode %s", a[2]);
			tirol_window_v1_order(w->tw, mode, strcmp(a[3], "-") ? find_win(a[3])->tw : NULL);
			sync_all(w->app);
		} else if (!strcmp(a[0], "key")) {
			struct win *w;
			NEED(2);
			w = find_win(a[1]);
			tirol_window_v1_make_key(w->tw);
			sync_all(w->app);
		} else if (!strcmp(a[0], "activate")) {
			struct app *p;
			NEED(2);
			p = find_app(a[1]);
			tirol_window_manager_v1_activate(p->manager);
			sync_all(p);
		} else if (!strcmp(a[0], "policy")) {
			struct app *p;
			NEED(3);
			p = find_app(a[1]);
			tirol_window_manager_v1_set_activation_policy(p->manager, policy_value(a[2]));
			sync_all(p);
		} else if (!strcmp(a[0], "fullscreen")) {
			struct win *w;
			NEED(3);
			w = find_win(a[1]);
			tirol_window_v1_set_fullscreen(w->tw, (uint32_t)atoi(a[2]));
			sync_all(w->app);
		} else if (!strcmp(a[0], "unsupported")) {
			struct win *w;
			NEED(3);
			w = find_win(a[1]);
			if (strcmp(a[2], "set_collection_behavior"))
				die("probe cannot send %s", a[2]);
			tirol_window_v1_set_collection_behavior(w->tw, 1);
			sync_all(w->app);
		} else if (!strcmp(a[0], "checkpoint")) {
			NEED(2);
			sync_all(NULL);
			checkpoint(a[1]);
		} else {
			die("unknown op %s", a[0]);
		}
	}
	fclose(f);
	for (int i = 0; i < nwins; i++) {
		if (wins[i].buffer)
			wl_buffer_destroy(wins[i].buffer);
		tirol_window_v1_destroy(wins[i].tw);
		xdg_toplevel_destroy(wins[i].toplevel);
		xdg_surface_destroy(wins[i].xdg);
		wl_surface_destroy(wins[i].surface);
	}
	for (int i = 0; i < napps; i++) {
		wl_display_roundtrip(apps[i].display);
		wl_display_disconnect(apps[i].display);
	}
	return 0;
}
