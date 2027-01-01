/* Fake guest app (test configuration only). Its window tree is a stub of
 * what U01 AppKit will publish: two windows, "Main" with an "OK" button and
 * "Inspector". Pressing OK retitles Main and posts AXTitleChanged. Key
 * events delivered by the stub router are printed. Stdout is the log. */
#define _GNU_SOURCE
#include "HIServices.h"
#include "hostports.h"
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

enum { App = 0, Main = 1, Inspector = 2, OK = 3 };
static char mainTitle[64] = "Main";
static int presses;

static int names(void *ctx, uint32_t e, char out[][32], int max)
{
    (void)ctx;
    static const char *common[] = { "AXRole", "AXTitle", "AXChildren" };
    if (e > OK || max < 5)
        return -1;
    int n = 0;
    for (int i = 0; i < 3; i++)
        strcpy(out[n++], common[i]);
    if (e == App) {
        strcpy(out[n++], "AXWindows");
        strcpy(out[n++], "AXFocusedWindow");
    } else if (e == OK) {
        strcpy(out[n++], "AXEnabled");
        strcpy(out[n++], "AXParent");
    }
    return n;
}

static AXError copy(void *ctx, uint32_t e, const char *a, HIAXValue *v)
{
    (void)ctx;
    static const char *roles[] = { "AXApplication", "AXWindow", "AXWindow",
                                   "AXButton" };
    static const char *titles[] = { "Fixture", 0, "Inspector", "OK" };
    if (e > OK)
        return kAXErrorInvalidUIElement;
    v->count = 0;
    if (!strcmp(a, "AXRole") || !strcmp(a, "AXTitle")) {
        const char *s = !strcmp(a, "AXRole") ? roles[e]
                        : e == Main          ? mainTitle
                                             : titles[e];
        v->kind = HIAXString;
        snprintf(v->string, sizeof v->string, "%s", s);
    } else if (!strcmp(a, "AXChildren") || (e == App && !strcmp(a, "AXWindows"))) {
        v->kind = HIAXElements;
        if (e == App) {
            v->elements[v->count++] = Main;
            v->elements[v->count++] = Inspector;
        } else if (e == Main) {
            v->elements[v->count++] = OK;
        }
    } else if (e == App && !strcmp(a, "AXFocusedWindow")) {
        v->kind = HIAXElement;
        v->elements[v->count++] = Main;
    } else if (e == OK && !strcmp(a, "AXEnabled")) {
        v->kind = HIAXBool;
        v->flag = 1;
    } else if (e == OK && !strcmp(a, "AXParent")) {
        v->kind = HIAXElement;
        v->elements[v->count++] = Main;
    } else {
        return kAXErrorAttributeUnsupported;
    }
    return kAXErrorSuccess;
}

static int actions(void *ctx, uint32_t e, char out[][32], int max)
{
    (void)ctx;
    if (e > OK)
        return -1;
    if (e != OK || max < 1)
        return 0;
    strcpy(out[0], "AXPress");
    return 1;
}

static AXError perform(void *ctx, uint32_t e, const char *action)
{
    (void)ctx;
    if (e > OK)
        return kAXErrorInvalidUIElement;
    if (e != OK || strcmp(action, "AXPress"))
        return kAXErrorActionUnsupported;
    presses++;
    snprintf(mainTitle, sizeof mainTitle, "Main (pressed %d)", presses);
    printf("app: OK pressed %d\n", presses);
    fflush(stdout);
    HIAXPostNotification(Main, "AXTitleChanged");
    return kAXErrorSuccess;
}

int main(void)
{
    static const HIAXProvider p = { 0, names, copy, actions, perform };
    if (!HIAXPublish(&p)) {
        fprintf(stderr, "app: publish failed\n");
        return 1;
    }
    int ev = HostConnect("events");
    if (ev < 0 || write(ev, "v0 F\n", 5) != 5) {
        fprintf(stderr, "app: no event router\n");
        return 1;
    }
    printf("app: ready %d\n", getpid());
    fflush(stdout);
    char buf[1024];
    size_t have = 0;
    for (;;) {
        HIServicesPump(20);
        struct pollfd q = { ev, POLLIN, 0 };
        if (poll(&q, 1, 20) <= 0)
            continue;
        ssize_t r = read(ev, buf + have, sizeof buf - 1 - have);
        if (r <= 0)
            return 0;
        have += (size_t)r;
        buf[have] = 0;
        char *nl;
        while ((nl = memchr(buf, '\n', have))) {
            *nl = 0;
            if (!strncmp(buf, "v0 k ", 5))
                printf("app: key %s\n", buf + 5);
            fflush(stdout);
            have -= (size_t)(nl + 1 - buf);
            memmove(buf, nl + 1, have);
        }
    }
}
