/* U11-2 host checks. Test configuration only: the tree below is a stub for
 * U11's real cells (one app, one window, a text field, a static text, a
 * button). Each check prints "ok <name>" or "FAIL <name>: <detail>"; the
 * names are the ones in vectors.json. Exit 1 if any check fails.
 */
#include "../axobserver.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- stub tree ---- */

enum { APP = 0, WIN = 1, FIELD = 2, LABEL = 3, BUTTON = 4, WIN2 = 5, NNODES = 6 };
#define PID 4242
#define OTHER_PID 4243

typedef struct {
    int exists;
    const char *role;
    char value[TIROL_AX_STRING_MAX + 1];
    int has_value, value_settable;
    Boolean focused;
    double x, y;
    int sets; /* set_value calls that reached the tree */
} Node;
static Node nodes[NNODES];

static void tree_reset(void) {
    memset(nodes, 0, sizeof nodes);
    nodes[APP] = (Node){.exists = 1, .role = "AXApplication"};
    nodes[WIN] = (Node){.exists = 1, .role = "AXWindow", .x = 100, .y = 200};
    nodes[FIELD] = (Node){.exists = 1, .role = "AXTextField", .has_value = 1, .value_settable = 1};
    strcpy(nodes[FIELD].value, "Your name");
    nodes[LABEL] = (Node){.exists = 1, .role = "AXStaticText", .has_value = 1};
    strcpy(nodes[LABEL].value, "Hello");
    nodes[BUTTON] = (Node){.exists = 1, .role = "AXButton"};
}

static Node *node_at(uint64_t n) { return n < NNODES && nodes[n].exists ? &nodes[n] : NULL; }

static AXError t_copy(void *ctx, uint64_t n, CFStringRef attr, TirolAXValue *out) {
    (void)ctx;
    Node *d = node_at(n);
    if (!d) return kAXErrorInvalidUIElement;
    if (attr == kAXRoleAttribute) {
        out->kind = TirolAXKindString;
        strcpy(out->u.string, d->role);
    } else if (attr == kAXValueAttribute && d->has_value) {
        out->kind = TirolAXKindString;
        strcpy(out->u.string, d->value);
    } else if (attr == kAXFocusedAttribute && n == FIELD) {
        out->kind = TirolAXKindBoolean;
        out->u.boolean = d->focused;
    } else if (attr == kAXPositionAttribute && (n == WIN || n == WIN2)) {
        out->kind = TirolAXKindPoint;
        out->u.point.x = d->x;
        out->u.point.y = d->y;
    } else {
        return kAXErrorAttributeUnsupported;
    }
    return kAXErrorSuccess;
}

static AXError t_settable(void *ctx, uint64_t n, CFStringRef attr, Boolean *s) {
    TirolAXValue v;
    AXError err = t_copy(ctx, n, attr, &v);
    if (err) return err;
    Node *d = node_at(n);
    *s = (attr == kAXValueAttribute && d->value_settable) || (attr == kAXFocusedAttribute) ||
         (attr == kAXPositionAttribute);
    return kAXErrorSuccess;
}

static AXError t_set(void *ctx, uint64_t n, CFStringRef attr, const TirolAXValue *v) {
    (void)ctx;
    Node *d = node_at(n);
    if (!d) return kAXErrorInvalidUIElement;
    d->sets++;
    if (attr == kAXValueAttribute) strcpy(d->value, v->u.string);
    else if (attr == kAXFocusedAttribute) d->focused = v->u.boolean;
    else if (attr == kAXPositionAttribute) { d->x = v->u.point.x; d->y = v->u.point.y; }
    else return kAXErrorAttributeUnsupported;
    return kAXErrorSuccess;
}

static const char *t_role(void *ctx, uint64_t n) {
    (void)ctx;
    Node *d = node_at(n);
    return d ? d->role : NULL;
}

static const TirolAXTreeOps ops = {t_copy, t_settable, t_set, t_role};

/* ---- observer callback log ---- */

#define MAX_LOG 512
typedef struct {
    AXObserverRef obs;
    pid_t pid;
    uint64_t node;
    CFStringRef notification;
    void *refcon;
} Call;
static Call calls[MAX_LOG];
static size_t ncalls;

typedef void (*Hook)(AXObserverRef o, void *refcon);
static Hook hook; /* optional action run inside the callback */

static void cb(AXObserverRef o, AXUIElementRef e, CFStringRef n, void *refcon) {
    Call c = {o, 0, 0, n, refcon};
    TirolAXUIElementGetNode(e, &c.pid, &c.node);
    if (ncalls < MAX_LOG) calls[ncalls++] = c;
    if (hook) hook(o, refcon);
}

static size_t count_for(AXObserverRef o, uint64_t node, CFStringRef n) {
    size_t k = 0;
    for (size_t i = 0; i < ncalls; i++)
        if (calls[i].obs == o && calls[i].node == node && calls[i].notification == n) k++;
    return k;
}

static size_t count_obs(AXObserverRef o) {
    size_t k = 0;
    for (size_t i = 0; i < ncalls; i++) k += calls[i].obs == o;
    return k;
}

/* ---- harness ---- */

static int failures;
static char detail[512];
#define CHECK(cond, ...)                                                   \
    do {                                                                   \
        if (!(cond)) {                                                     \
            snprintf(detail, sizeof detail, __VA_ARGS__);                  \
            return 0;                                                      \
        }                                                                  \
    } while (0)

static void run(const char *name, int (*fn)(void)) {
    tree_reset();
    ncalls = 0;
    hook = NULL;
    detail[0] = 0;
    if (fn()) {
        printf("ok %s\n", name);
    } else {
        printf("FAIL %s: %s\n", name, detail);
        failures++;
    }
    fflush(stdout);
}

static CFTypeRef str(const char *s) {
    TirolAXValue v;
    memset(&v, 0, sizeof v);
    v.kind = TirolAXKindString;
    snprintf(v.u.string, sizeof v.u.string, "%s", s);
    return TirolAXBoxCreate(&v);
}
static CFTypeRef boolean(Boolean b) {
    TirolAXValue v = {.kind = TirolAXKindBoolean};
    v.u.boolean = b;
    return TirolAXBoxCreate(&v);
}
static CFTypeRef point(double x, double y) {
    TirolAXValue v = {.kind = TirolAXKindPoint};
    v.u.point.x = x;
    v.u.point.y = y;
    return TirolAXBoxCreate(&v);
}
static CFTypeRef number(double d) {
    TirolAXValue v = {.kind = TirolAXKindNumber};
    v.u.number = d;
    return TirolAXBoxCreate(&v);
}

static AXError set(uint64_t node, CFStringRef attr, CFTypeRef v) {
    AXUIElementRef e = TirolAXUIElementCreate(PID, node);
    AXError err = AXUIElementSetAttributeValue(e, attr, v);
    CFRelease(e);
    CFRelease(v);
    return err;
}

static AXError add(AXObserverRef o, uint64_t node, CFStringRef n, void *refcon) {
    AXUIElementRef e = TirolAXUIElementCreate(PID, node);
    AXError err = AXObserverAddNotification(o, e, n, refcon);
    CFRelease(e);
    return err;
}

static AXError rem(AXObserverRef o, uint64_t node, CFStringRef n) {
    AXUIElementRef e = TirolAXUIElementCreate(PID, node);
    AXError err = AXObserverRemoveNotification(o, e, n);
    CFRelease(e);
    return err;
}

static AXObserverRef mkobs(void) {
    AXObserverRef o = NULL;
    AXError err = AXObserverCreate(PID, cb, &o);
    if (err || !o) {
        fprintf(stderr, "AXObserverCreate failed: %d\n", err);
        exit(2);
    }
    return o;
}

static int field_value_is(const char *want) {
    AXUIElementRef e = TirolAXUIElementCreate(PID, FIELD);
    CFTypeRef v = NULL;
    AXError err = AXUIElementCopyAttributeValue(e, kAXValueAttribute, &v);
    CFRelease(e);
    const TirolAXValue *tv = TirolAXBoxGet(v);
    int ok = !err && tv && tv->kind == TirolAXKindString && strcmp(tv->u.string, want) == 0;
    if (v) CFRelease(v);
    return ok;
}

static int rA, rB, rC; /* refcon targets */

/* ---- checks ---- */

static int set_value_updates(void) {
    CHECK(set(FIELD, kAXValueAttribute, str("Ada Lovelace")) == kAXErrorSuccess, "set failed");
    CHECK(field_value_is("Ada Lovelace"), "copy does not read back the new value");
    CHECK(nodes[FIELD].sets == 1, "tree saw %d sets", nodes[FIELD].sets);
    return 1;
}

static int no_delivery_before_drain(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    CHECK(set(FIELD, kAXValueAttribute, str("x")) == 0, "set");
    CHECK(ncalls == 0, "%zu callbacks before drain", ncalls);
    CHECK(TirolAXObserverDrain(a) == 1, "drain did not deliver one");
    CHECK(TirolAXObserverDrain(a) == 0, "second drain delivered again");
    CFRelease(a);
    return 1;
}

static int value_changed_once_each(void) {
    AXObserverRef a = mkobs(), b = mkobs(), c = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add a");
    CHECK(add(b, FIELD, kAXValueChangedNotification, &rB) == 0, "add b");
    CHECK(add(c, APP, kAXValueChangedNotification, &rC) == 0, "add c on app");
    CHECK(set(FIELD, kAXValueAttribute, str("Ada")) == 0, "set");
    size_t made = TirolAXObserverDrain(NULL);
    CHECK(count_for(a, FIELD, kAXValueChangedNotification) == 1, "a got %zu", count_obs(a));
    CHECK(count_for(b, FIELD, kAXValueChangedNotification) == 1, "b got %zu", count_obs(b));
    CHECK(count_for(c, FIELD, kAXValueChangedNotification) == 1, "c (app) got %zu", count_obs(c));
    CHECK(made == 3 && ncalls == 3, "drain made %zu callbacks, want 3", made);
    for (size_t i = 0; i < ncalls; i++) {
        void *want = calls[i].obs == a ? (void *)&rA : calls[i].obs == b ? (void *)&rB : (void *)&rC;
        CHECK(calls[i].refcon == want, "wrong refcon");
        CHECK(calls[i].pid == PID, "wrong pid");
        CHECK(strcmp(TirolAXStringUTF8(calls[i].notification), "AXValueChanged") == 0, "wrong name");
    }
    CFRelease(a); CFRelease(b); CFRelease(c);
    return 1;
}

static int removed_observer_stops(void) {
    AXObserverRef a = mkobs(), b = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add a");
    CHECK(add(b, FIELD, kAXValueChangedNotification, &rB) == 0, "add b");
    CHECK(rem(a, FIELD, kAXValueChangedNotification) == 0, "remove a");
    CHECK(set(FIELD, kAXValueAttribute, str("one")) == 0, "set");
    TirolAXObserverDrain(NULL);
    CHECK(count_obs(a) == 0, "removed observer a got %zu", count_obs(a));
    CHECK(count_obs(b) == 1, "b got %zu", count_obs(b));
    CHECK(rem(a, FIELD, kAXValueChangedNotification) == kAXErrorNotificationNotRegistered,
          "second remove did not report not registered");
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "re-add after remove");
    CFRelease(a); CFRelease(b);
    return 1;
}

static int removed_before_drain(void) {
    AXObserverRef a = mkobs(), b = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add a");
    CHECK(add(b, FIELD, kAXValueChangedNotification, &rB) == 0, "add b");
    CHECK(set(FIELD, kAXValueAttribute, str("queued")) == 0, "set");
    CHECK(rem(b, FIELD, kAXValueChangedNotification) == 0, "remove b");
    TirolAXObserverDrain(NULL);
    CHECK(count_obs(b) == 0, "b removed after post, before drain, still got %zu", count_obs(b));
    CHECK(count_obs(a) == 1, "a got %zu", count_obs(a));
    CFRelease(a); CFRelease(b);
    return 1;
}

static int readonly_set_unsupported(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, APP, kAXValueChangedNotification, &rA) == 0, "add");
    AXError err = set(LABEL, kAXValueAttribute, str("hacked"));
    CHECK(err == kAXErrorAttributeUnsupported, "set read-only AXValue returned %d, want %d", err,
          kAXErrorAttributeUnsupported);
    err = set(FIELD, kAXRoleAttribute, str("AXButton"));
    CHECK(err == kAXErrorAttributeUnsupported, "set read-only AXRole returned %d", err);
    CHECK(strcmp(nodes[LABEL].value, "Hello") == 0, "label changed to '%s'", nodes[LABEL].value);
    CHECK(nodes[LABEL].sets == 0 && nodes[FIELD].sets == 0, "tree set_value reached");
    TirolAXObserverDrain(NULL);
    CHECK(ncalls == 0, "%zu notifications for a refused set", ncalls);
    CFRelease(a);
    return 1;
}

static int unknown_attribute(void) {
    CFStringRef foo = TirolAXString("AXNoSuchAttribute");
    CHECK(set(FIELD, foo, str("x")) == kAXErrorAttributeUnsupported, "set unknown");
    CHECK(set(BUTTON, kAXValueAttribute, str("x")) == kAXErrorAttributeUnsupported, "button has no AXValue");
    AXUIElementRef e = TirolAXUIElementCreate(PID, FIELD);
    Boolean s = 1;
    CHECK(AXUIElementIsAttributeSettable(e, foo, &s) == kAXErrorAttributeUnsupported && s == 0,
          "settable(unknown)");
    CFRelease(e);
    return 1;
}

static int is_settable(void) {
    AXUIElementRef f = TirolAXUIElementCreate(PID, FIELD), l = TirolAXUIElementCreate(PID, LABEL);
    Boolean s = 0;
    CHECK(AXUIElementIsAttributeSettable(f, kAXValueAttribute, &s) == 0 && s == 1, "field AXValue");
    CHECK(AXUIElementIsAttributeSettable(f, kAXRoleAttribute, &s) == 0 && s == 0, "field AXRole");
    CHECK(AXUIElementIsAttributeSettable(l, kAXValueAttribute, &s) == 0 && s == 0, "label AXValue");
    CHECK(AXUIElementIsAttributeSettable(f, kAXValueAttribute, NULL) == kAXErrorIllegalArgument, "NULL out");
    CHECK(AXUIElementIsAttributeSettable(NULL, kAXValueAttribute, &s) == kAXErrorIllegalArgument, "NULL el");
    CFRelease(f); CFRelease(l);
    return 1;
}

static int wrong_kind_and_args(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    CHECK(set(FIELD, kAXValueAttribute, number(3)) == kAXErrorIllegalArgument, "number into string");
    AXUIElementRef e = TirolAXUIElementCreate(PID, FIELD);
    CHECK(AXUIElementSetAttributeValue(e, kAXValueAttribute, NULL) == kAXErrorIllegalArgument, "NULL value");
    CHECK(AXUIElementSetAttributeValue(e, kAXValueAttribute, e) == kAXErrorIllegalArgument, "element as value");
    CHECK(AXUIElementSetAttributeValue(e, NULL, NULL) == kAXErrorIllegalArgument, "NULL attr");
    CFRelease(e);
    CHECK(nodes[FIELD].sets == 0, "tree reached");
    TirolAXObserverDrain(NULL);
    CHECK(ncalls == 0, "notified");
    CFRelease(a);
    return 1;
}

static int invalid_element(void) {
    CHECK(set(99, kAXValueAttribute, str("x")) == kAXErrorInvalidUIElement, "missing node");
    AXUIElementRef e = TirolAXUIElementCreate(OTHER_PID, FIELD);
    CFTypeRef v = str("x");
    CHECK(AXUIElementSetAttributeValue(e, kAXValueAttribute, v) == kAXErrorInvalidUIElement, "no tree for pid");
    CFRelease(v);
    CFRelease(e);
    return 1;
}

static int focus_changed(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, APP, kAXFocusedUIElementChangedNotification, &rA) == 0, "add");
    CHECK(set(FIELD, kAXFocusedAttribute, boolean(1)) == 0, "focus");
    CHECK(nodes[FIELD].focused == 1, "not focused");
    TirolAXObserverDrain(a);
    CHECK(count_for(a, FIELD, kAXFocusedUIElementChangedNotification) == 1, "got %zu", ncalls);
    CHECK(set(FIELD, kAXFocusedAttribute, boolean(0)) == 0, "unfocus");
    TirolAXObserverDrain(a);
    CHECK(ncalls == 1, "unfocus notified");
    CHECK(TirolAXPostNotification(PID, BUTTON, kAXFocusedUIElementChangedNotification) == 0, "app post");
    TirolAXObserverDrain(a);
    CHECK(count_for(a, BUTTON, kAXFocusedUIElementChangedNotification) == 1, "app-side focus");
    CFRelease(a);
    return 1;
}

static int window_moved(void) {
    AXObserverRef a = mkobs(), b = mkobs();
    CHECK(add(a, WIN, kAXWindowMovedNotification, &rA) == 0, "add on window");
    CHECK(add(b, FIELD, kAXWindowMovedNotification, &rB) == 0, "add on field");
    CHECK(set(WIN, kAXPositionAttribute, point(10, 20)) == 0, "move");
    CHECK(nodes[WIN].x == 10 && nodes[WIN].y == 20, "not moved");
    TirolAXObserverDrain(NULL);
    CHECK(count_for(a, WIN, kAXWindowMovedNotification) == 1, "a got %zu", count_obs(a));
    CHECK(count_obs(b) == 0, "field registration got window's move");
    CHECK(TirolAXPostNotification(PID, WIN, kAXWindowMovedNotification) == 0, "app post");
    TirolAXObserverDrain(NULL);
    CHECK(count_for(a, WIN, kAXWindowMovedNotification) == 2, "app-side move not delivered");
    CFRelease(a); CFRelease(b);
    return 1;
}

static int window_created(void) {
    AXObserverRef a = mkobs(), b = mkobs();
    CHECK(add(a, APP, kAXWindowCreatedNotification, &rA) == 0, "add on app");
    CHECK(add(b, WIN, kAXWindowCreatedNotification, &rB) == 0, "add on window 1");
    nodes[WIN2] = (Node){.exists = 1, .role = "AXWindow"};
    CHECK(TirolAXPostNotification(PID, WIN2, kAXWindowCreatedNotification) == 0, "post");
    TirolAXObserverDrain(NULL);
    CHECK(count_for(a, WIN2, kAXWindowCreatedNotification) == 1, "app got %zu", count_obs(a));
    CHECK(count_obs(b) == 0, "window 1 registration got window 2's creation");
    CFRelease(a); CFRelease(b);
    return 1;
}

static int registration_errors(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rB) == kAXErrorNotificationAlreadyRegistered, "dup");
    CHECK(rem(a, LABEL, kAXValueChangedNotification) == kAXErrorNotificationNotRegistered, "remove unknown");
    CHECK(add(a, FIELD, TirolAXString("AXNoSuchNotification"), NULL) == kAXErrorNotificationUnsupported,
          "unknown notification");
    AXUIElementRef other = TirolAXUIElementCreate(OTHER_PID, FIELD);
    CHECK(AXObserverAddNotification(a, other, kAXValueChangedNotification, NULL) == kAXErrorIllegalArgument,
          "element of another pid");
    CFRelease(other);
    CHECK(AXObserverAddNotification(NULL, NULL, kAXValueChangedNotification, NULL) ==
              kAXErrorInvalidUIElementObserver, "NULL observer");
    AXUIElementRef e = TirolAXUIElementCreate(PID, FIELD);
    CHECK(AXObserverAddNotification((AXObserverRef)(void *)e, e, kAXValueChangedNotification, NULL) ==
              kAXErrorInvalidUIElementObserver, "element as observer");
    CFRelease(e);
    AXObserverRef o = (AXObserverRef)1;
    CHECK(AXObserverCreate(PID, NULL, &o) == kAXErrorIllegalArgument && o == NULL, "NULL callback");
    CHECK(TirolAXPostNotification(PID, FIELD, TirolAXString("AXNoSuchNotification")) ==
              kAXErrorNotificationUnsupported, "post unknown");
    CFRelease(a);
    return 1;
}

/* Inside a's callback: remove b's registration, and set the field once. */
static AXObserverRef g_b;
static int hook_runs;
static void reentrant_hook(AXObserverRef o, void *refcon) {
    (void)o;
    if (refcon != &rA || hook_runs++) return;
    rem(g_b, FIELD, kAXValueChangedNotification);
    set(FIELD, kAXValueAttribute, str("from callback"));
}

static int callback_reentrancy(void) {
    AXObserverRef a = mkobs(), b = mkobs();
    g_b = b;
    hook_runs = 0;
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add a");
    CHECK(add(b, FIELD, kAXValueChangedNotification, &rB) == 0, "add b");
    CHECK(set(FIELD, kAXValueAttribute, str("first")) == 0, "set");
    hook = reentrant_hook;
    size_t made = TirolAXObserverDrain(NULL);
    CHECK(count_obs(b) == 0, "b removed inside a's callback still got %zu", count_obs(b));
    CHECK(count_obs(a) == 2, "a got %zu, want 2 (original and callback's set)", count_obs(a));
    CHECK(made == 2, "drain made %zu", made);
    CHECK(field_value_is("from callback"), "callback's set lost");
    CHECK(TirolAXObserverDrain(NULL) == 0, "left pending");
    CFRelease(a); CFRelease(b);
    return 1;
}

static void release_self_hook(AXObserverRef o, void *refcon) {
    (void)refcon;
    CFRelease(o);
}

static int observer_release(void) {
    TirolAXStats s0, s1;
    TirolAXGetStats(&s0);
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    CHECK(set(FIELD, kAXValueAttribute, str("pending")) == 0, "set");
    CFRelease(a);
    CHECK(TirolAXObserverDrain(NULL) == 0 && ncalls == 0, "released observer got a delivery");
    /* Released by its own callback, with a second notification still queued. */
    AXObserverRef b = mkobs();
    CHECK(add(b, FIELD, kAXValueChangedNotification, &rB) == 0, "add b");
    CHECK(set(FIELD, kAXValueAttribute, str("one")) == 0 && set(FIELD, kAXValueAttribute, str("two")) == 0, "sets");
    hook = release_self_hook;
    CHECK(TirolAXObserverDrain(NULL) == 1, "delivered after self-release");
    TirolAXGetStats(&s1);
    CHECK(s1.live_observers == s0.live_observers, "observers leaked: %zu -> %zu", s0.live_observers,
          s1.live_observers);
    return 1;
}

static int queue_full(void) {
    TirolAXStats s0, s1;
    TirolAXGetStats(&s0);
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    for (int i = 0; i < TIROL_AX_MAX_PENDING; i++)
        CHECK(TirolAXPostNotification(PID, FIELD, kAXValueChangedNotification) == 0, "post %d", i);
    CHECK(TirolAXPostNotification(PID, FIELD, kAXValueChangedNotification) == kAXErrorCannotComplete,
          "overflow not reported");
    TirolAXGetStats(&s1);
    CHECK(s1.dropped_full == s0.dropped_full + 1, "drop not counted");
    CHECK(TirolAXObserverDrain(a) == TIROL_AX_MAX_PENDING, "delivered %zu", ncalls);
    CFRelease(a);
    return 1;
}

static int unregister_tree(void) {
    AXObserverRef a = mkobs();
    CHECK(add(a, FIELD, kAXValueChangedNotification, &rA) == 0, "add");
    CHECK(set(FIELD, kAXValueAttribute, str("x")) == 0, "set");
    CHECK(TirolAXUnregisterTree(PID) == 0, "unregister");
    CHECK(TirolAXObserverDrain(NULL) == 0, "delivered for a gone app");
    CHECK(set(FIELD, kAXValueAttribute, str("y")) == kAXErrorInvalidUIElement, "set on gone app");
    CHECK(TirolAXRegisterTree(PID, &ops, NULL) == 0, "re-register");
    CFRelease(a);
    return 1;
}

static int no_leaks(void) {
    TirolAXStats s;
    TirolAXGetStats(&s);
    CHECK(s.live_elements == 0 && s.live_boxes == 0 && s.live_observers == 0,
          "live elements %zu boxes %zu observers %zu", s.live_elements, s.live_boxes, s.live_observers);
    return 1;
}

int main(void) {
    if (TirolAXRegisterTree(PID, &ops, NULL)) return 2;
    run("set_value_updates", set_value_updates);
    run("value_changed_once_each", value_changed_once_each);
    run("no_delivery_before_drain", no_delivery_before_drain);
    run("removed_observer_stops", removed_observer_stops);
    run("removed_before_drain", removed_before_drain);
    run("readonly_set_unsupported", readonly_set_unsupported);
    run("unknown_attribute", unknown_attribute);
    run("is_settable", is_settable);
    run("wrong_kind_and_args", wrong_kind_and_args);
    run("invalid_element", invalid_element);
    run("focus_changed", focus_changed);
    run("window_moved", window_moved);
    run("window_created", window_created);
    run("registration_errors", registration_errors);
    run("callback_reentrancy", callback_reentrancy);
    run("observer_release", observer_release);
    run("queue_full", queue_full);
    run("unregister_tree", unregister_tree);
    run("no_leaks", no_leaks);
    printf("%s %d failed\n", failures ? "FAIL" : "PASS", failures);
    return failures ? 1 : 0;
}
