/* Tirol AX attribute setting and observer notifications (U11-2).
 * Original code, Apache-2.0. See axobserver.h for the interface.
 *
 * Objects (elements, observers, value boxes) share a header with a magic word
 * and a reference count so CFRetain/CFRelease can dispatch and reject foreign
 * pointers. Observers keep registrations in a fixed table and pending
 * deliveries in a fixed ring; each pending entry names the registration it was
 * matched to at post time, so removing the registration cancels it.
 */
#include "axobserver.h"
#include <stdlib.h>
#include <string.h>

#define MAGIC_ELEMENT 0x54415845u  /* 'TAXE' */
#define MAGIC_OBSERVER 0x5441584fu /* 'TAXO' */
#define MAGIC_BOX 0x54415842u      /* 'TAXB' */

typedef struct {
    uint32_t magic;
    uint32_t refs;
} Header;

struct __AXUIElement {
    Header h;
    pid_t pid;
    uint64_t node;
};

typedef struct {
    uint64_t id; /* 0 = free slot */
    pid_t pid;
    uint64_t node;
    CFStringRef notification;
    void *refcon;
} Registration;

typedef struct {
    uint64_t seq;
    uint64_t reg_id;
    pid_t pid;
    uint64_t node;
    CFStringRef notification;
} Pending;

struct __AXObserver {
    Header h;
    pid_t pid;
    AXObserverCallback callback;
    Registration regs[TIROL_AX_MAX_REGISTRATIONS];
    Pending ring[TIROL_AX_MAX_PENDING];
    size_t head, count;
    int zombie; /* released while a drain was running; freed after it */
};

typedef struct {
    Header h;
    TirolAXValue v;
} Box;

static struct {
    pid_t pid;
    const TirolAXTreeOps *ops;
    void *ctx;
    int used;
} trees[TIROL_AX_MAX_TREES];

static AXObserverRef observers[TIROL_AX_MAX_OBSERVERS];
static uint64_t next_reg_id = 1, next_seq = 1;
static int draining;
static TirolAXStats stats;

/* ---- interned strings ---- */

#define MAX_STRINGS 256
#define MAX_STRING_LEN 127
static char strings[MAX_STRINGS][MAX_STRING_LEN + 1];
static size_t nstrings;

CFStringRef TirolAXString(const char *utf8) {
    if (!utf8) return NULL;
    size_t n = strlen(utf8);
    if (n > MAX_STRING_LEN) return NULL;
    for (size_t i = 0; i < nstrings; i++)
        if (strcmp(strings[i], utf8) == 0) return (CFStringRef)strings[i];
    if (nstrings == MAX_STRINGS) return NULL;
    memcpy(strings[nstrings], utf8, n + 1);
    return (CFStringRef)strings[nstrings++];
}

const char *TirolAXStringUTF8(CFStringRef s) { return (const char *)s; }

static int known_notification(CFStringRef n) {
    return n && (n == kAXValueChangedNotification || n == kAXFocusedUIElementChangedNotification ||
                 n == kAXWindowCreatedNotification || n == kAXWindowMovedNotification);
}

/* ---- boxes and reference counting ---- */

static int box_valid(const TirolAXValue *v) {
    switch (v->kind) {
    case TirolAXKindString:
        return memchr(v->u.string, 0, sizeof v->u.string) != NULL;
    case TirolAXKindNumber:
    case TirolAXKindPoint:
        return 1;
    case TirolAXKindBoolean:
        return v->u.boolean <= 1;
    }
    return 0;
}

CFTypeRef TirolAXBoxCreate(const TirolAXValue *v) {
    if (!v || !box_valid(v)) return NULL;
    Box *b = calloc(1, sizeof *b);
    if (!b) return NULL;
    b->h.magic = MAGIC_BOX;
    b->h.refs = 1;
    b->v = *v;
    stats.live_boxes++;
    return b;
}

const TirolAXValue *TirolAXBoxGet(CFTypeRef box) {
    const Box *b = box;
    return b && b->h.magic == MAGIC_BOX ? &b->v : NULL;
}

static uint32_t magic_of(CFTypeRef cf) { return cf ? ((const Header *)cf)->magic : 0; }

CFTypeRef CFRetain(CFTypeRef cf) {
    uint32_t m = magic_of(cf);
    if (m == MAGIC_ELEMENT || m == MAGIC_OBSERVER || m == MAGIC_BOX) ((Header *)cf)->refs++;
    return cf;
}

static void observer_free(AXObserverRef o) {
    for (size_t i = 0; i < TIROL_AX_MAX_OBSERVERS; i++)
        if (observers[i] == o) observers[i] = NULL;
    o->h.magic = 0;
    stats.live_observers--;
    free(o);
}

void CFRelease(CFTypeRef cf) {
    uint32_t m = magic_of(cf);
    if (m != MAGIC_ELEMENT && m != MAGIC_OBSERVER && m != MAGIC_BOX) return;
    Header *h = (Header *)cf;
    if (--h->refs) return;
    if (m == MAGIC_OBSERVER) {
        AXObserverRef o = (AXObserverRef)cf;
        memset(o->regs, 0, sizeof o->regs);
        o->count = 0;
        if (draining) { o->zombie = 1; return; }
        observer_free(o);
        return;
    }
    if (m == MAGIC_ELEMENT) stats.live_elements--;
    else stats.live_boxes--;
    h->magic = 0;
    free(h);
}

/* ---- trees ---- */

static int tree_index(pid_t pid) {
    for (int i = 0; i < TIROL_AX_MAX_TREES; i++)
        if (trees[i].used && trees[i].pid == pid) return i;
    return -1;
}

AXError TirolAXRegisterTree(pid_t pid, const TirolAXTreeOps *ops, void *ctx) {
    if (!ops || !ops->copy_value || !ops->is_settable || !ops->set_value || !ops->node_role)
        return kAXErrorIllegalArgument;
    int i = tree_index(pid);
    if (i < 0)
        for (i = 0; i < TIROL_AX_MAX_TREES && trees[i].used; i++) {}
    if (i == TIROL_AX_MAX_TREES) return kAXErrorCannotComplete;
    trees[i].pid = pid;
    trees[i].ops = ops;
    trees[i].ctx = ctx;
    trees[i].used = 1;
    return kAXErrorSuccess;
}

static void drop_pending(AXObserverRef o, pid_t pid);

AXError TirolAXUnregisterTree(pid_t pid) {
    int i = tree_index(pid);
    if (i < 0) return kAXErrorIllegalArgument;
    trees[i].used = 0;
    for (size_t k = 0; k < TIROL_AX_MAX_OBSERVERS; k++)
        if (observers[k]) drop_pending(observers[k], pid);
    return kAXErrorSuccess;
}

/* ---- elements ---- */

AXUIElementRef TirolAXUIElementCreate(pid_t pid, uint64_t node) {
    struct __AXUIElement *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->h.magic = MAGIC_ELEMENT;
    e->h.refs = 1;
    e->pid = pid;
    e->node = node;
    stats.live_elements++;
    return e;
}

AXUIElementRef AXUIElementCreateApplication(pid_t pid) { return TirolAXUIElementCreate(pid, 0); }

static const struct __AXUIElement *as_element(AXUIElementRef e) {
    return magic_of(e) == MAGIC_ELEMENT ? e : NULL;
}

AXError TirolAXUIElementGetNode(AXUIElementRef ref, pid_t *pid, uint64_t *node) {
    const struct __AXUIElement *e = as_element(ref);
    if (!e || !pid || !node) return kAXErrorIllegalArgument;
    *pid = e->pid;
    *node = e->node;
    return kAXErrorSuccess;
}

/* Resolves an element to its tree: no tree for the pid means the app is gone. */
static AXError resolve(AXUIElementRef ref, CFStringRef attr, int *tree) {
    const struct __AXUIElement *e = as_element(ref);
    if (!e || !attr) return kAXErrorIllegalArgument;
    *tree = tree_index(e->pid);
    return *tree < 0 ? kAXErrorInvalidUIElement : kAXErrorSuccess;
}

AXError AXUIElementCopyAttributeValue(AXUIElementRef ref, CFStringRef attr, CFTypeRef *value) {
    int t;
    if (!value) return kAXErrorIllegalArgument;
    *value = NULL;
    AXError err = resolve(ref, attr, &t);
    if (err) return err;
    TirolAXValue v;
    memset(&v, 0, sizeof v);
    err = trees[t].ops->copy_value(trees[t].ctx, as_element(ref)->node, attr, &v);
    if (err) return err;
    *value = TirolAXBoxCreate(&v);
    return *value ? kAXErrorSuccess : kAXErrorFailure;
}

AXError AXUIElementIsAttributeSettable(AXUIElementRef ref, CFStringRef attr, Boolean *settable) {
    int t;
    if (!settable) return kAXErrorIllegalArgument;
    *settable = 0;
    AXError err = resolve(ref, attr, &t);
    if (err) return err;
    Boolean s = 0;
    err = trees[t].ops->is_settable(trees[t].ctx, as_element(ref)->node, attr, &s);
    if (err) return err;
    *settable = s ? 1 : 0;
    return kAXErrorSuccess;
}

/* The notification an AX-initiated set of attr on a node with this role causes. */
static CFStringRef notification_for_set(CFStringRef attr, const char *role, const TirolAXValue *v) {
    if (attr == kAXValueAttribute) return kAXValueChangedNotification;
    if (attr == kAXFocusedAttribute && v->kind == TirolAXKindBoolean && v->u.boolean)
        return kAXFocusedUIElementChangedNotification;
    if (attr == kAXPositionAttribute && role && strcmp(role, "AXWindow") == 0)
        return kAXWindowMovedNotification;
    return NULL;
}

AXError AXUIElementSetAttributeValue(AXUIElementRef ref, CFStringRef attr, CFTypeRef value) {
    int t;
    AXError err = resolve(ref, attr, &t);
    if (err) return err;
    const TirolAXValue *v = TirolAXBoxGet(value);
    if (!v) return kAXErrorIllegalArgument;
    uint64_t node = as_element(ref)->node;
    void *ctx = trees[t].ctx;
    const TirolAXTreeOps *ops = trees[t].ops;

    Boolean settable = 0;
    err = ops->is_settable(ctx, node, attr, &settable);
    if (err) return err;
#ifndef TIROL_AX_MUTANT_SETTABLE_BYPASS
    if (!settable) return kAXErrorAttributeUnsupported;
#endif
    TirolAXValue cur;
    memset(&cur, 0, sizeof cur);
    err = ops->copy_value(ctx, node, attr, &cur);
    if (err) return err;
    if (cur.kind != v->kind) return kAXErrorIllegalArgument;
    err = ops->set_value(ctx, node, attr, v);
    if (err) return err;

    CFStringRef n = notification_for_set(attr, ops->node_role(ctx, node), v);
    if (n) {
        AXError perr = TirolAXPostNotification(as_element(ref)->pid, node, n);
#ifdef TIROL_AX_MUTANT_DOUBLE_POST
        perr = TirolAXPostNotification(as_element(ref)->pid, node, n);
#endif
        /* The value is set; a full queue is reported but does not undo it. */
        if (perr) return perr;
    }
    return kAXErrorSuccess;
}

/* ---- observers ---- */

static AXObserverRef as_observer(AXObserverRef o) {
    return magic_of(o) == MAGIC_OBSERVER && !o->zombie ? o : NULL;
}

AXError AXObserverCreate(pid_t application, AXObserverCallback callback, AXObserverRef *out) {
    if (!out) return kAXErrorIllegalArgument;
    *out = NULL;
    if (!callback || application <= 0) return kAXErrorIllegalArgument;
    size_t slot = 0;
    while (slot < TIROL_AX_MAX_OBSERVERS && observers[slot]) slot++;
    if (slot == TIROL_AX_MAX_OBSERVERS) return kAXErrorCannotComplete;
    AXObserverRef o = calloc(1, sizeof *o);
    if (!o) return kAXErrorFailure;
    o->h.magic = MAGIC_OBSERVER;
    o->h.refs = 1;
    o->pid = application;
    o->callback = callback;
    observers[slot] = o;
    stats.live_observers++;
    *out = o;
    return kAXErrorSuccess;
}

static Registration *find_reg(AXObserverRef o, pid_t pid, uint64_t node, CFStringRef n) {
    for (size_t i = 0; i < TIROL_AX_MAX_REGISTRATIONS; i++) {
        Registration *r = &o->regs[i];
        if (r->id && r->pid == pid && r->node == node && r->notification == n) return r;
    }
    return NULL;
}

AXError AXObserverAddNotification(AXObserverRef obs, AXUIElementRef ref, CFStringRef n, void *refcon) {
    AXObserverRef o = as_observer(obs);
    if (!o) return kAXErrorInvalidUIElementObserver;
    const struct __AXUIElement *e = as_element(ref);
    if (!e || !n) return kAXErrorIllegalArgument;
    if (e->pid != o->pid) return kAXErrorIllegalArgument;
    if (!known_notification(n)) return kAXErrorNotificationUnsupported;
    if (find_reg(o, e->pid, e->node, n)) return kAXErrorNotificationAlreadyRegistered;
    for (size_t i = 0; i < TIROL_AX_MAX_REGISTRATIONS; i++) {
        Registration *r = &o->regs[i];
        if (r->id) continue;
        r->id = next_reg_id++;
        r->pid = e->pid;
        r->node = e->node;
        r->notification = n;
        r->refcon = refcon;
        return kAXErrorSuccess;
    }
    return kAXErrorCannotComplete;
}

AXError AXObserverRemoveNotification(AXObserverRef obs, AXUIElementRef ref, CFStringRef n) {
    AXObserverRef o = as_observer(obs);
    if (!o) return kAXErrorInvalidUIElementObserver;
    const struct __AXUIElement *e = as_element(ref);
    if (!e || !n) return kAXErrorIllegalArgument;
    Registration *r = find_reg(o, e->pid, e->node, n);
    if (!r) return kAXErrorNotificationNotRegistered;
#ifndef TIROL_AX_MUTANT_REMOVE_NOOP
    memset(r, 0, sizeof *r);
#endif
    return kAXErrorSuccess;
}

static Registration *reg_by_id(AXObserverRef o, uint64_t id) {
    for (size_t i = 0; i < TIROL_AX_MAX_REGISTRATIONS; i++)
        if (o->regs[i].id == id) return &o->regs[i];
    return NULL;
}

static void drop_pending(AXObserverRef o, pid_t pid) {
    size_t keep = 0;
    for (size_t i = 0; i < o->count; i++) {
        Pending p = o->ring[(o->head + i) % TIROL_AX_MAX_PENDING];
        if (p.pid != pid) o->ring[(o->head + keep++) % TIROL_AX_MAX_PENDING] = p;
    }
    o->count = keep;
}

AXError TirolAXPostNotification(pid_t pid, uint64_t node, CFStringRef n) {
    if (!known_notification(n)) return kAXErrorNotificationUnsupported;
    if (tree_index(pid) < 0) return kAXErrorInvalidUIElement;
    stats.posted++;
    uint64_t seq = next_seq++;
    AXError result = kAXErrorSuccess;
    for (size_t k = 0; k < TIROL_AX_MAX_OBSERVERS; k++) {
        AXObserverRef o = as_observer(observers[k]);
        if (!o || o->pid != pid) continue;
        for (size_t i = 0; i < TIROL_AX_MAX_REGISTRATIONS; i++) {
            Registration *r = &o->regs[i];
            if (!r->id || r->notification != n || r->pid != pid) continue;
            if (r->node != node && r->node != 0) continue;
            if (o->count == TIROL_AX_MAX_PENDING) {
                stats.dropped_full++;
                result = kAXErrorCannotComplete;
                continue;
            }
            o->ring[(o->head + o->count++) % TIROL_AX_MAX_PENDING] =
                (Pending){seq, r->id, pid, node, n};
            stats.queued++;
        }
    }
    return result;
}

/* Delivers the head of o's queue if its registration still exists. */
static size_t deliver_one(AXObserverRef o) {
    Pending p = o->ring[o->head];
    o->head = (o->head + 1) % TIROL_AX_MAX_PENDING;
    o->count--;
    Registration *r = reg_by_id(o, p.reg_id);
#ifdef TIROL_AX_MUTANT_DELIVER_STALE
    static Registration ghost; /* stands in for the removed registration */
    if (!r) r = &ghost;
#else
    if (!r) return 0;
#endif
    AXUIElementRef e = TirolAXUIElementCreate(p.pid, p.node);
    if (!e) return 0;
    o->h.refs++; /* keep o alive across the callback even if it is released */
    o->callback(o, e, p.notification, r->refcon);
    CFRelease(e);
    if (--o->h.refs == 0) { /* released by its own callback */
        memset(o->regs, 0, sizeof o->regs);
        o->count = 0;
        o->zombie = 1;
    }
    stats.delivered++;
    return 1;
}

size_t TirolAXObserverDrain(AXObserverRef obs) {
    if (draining) return 0;
    if (obs && !as_observer(obs)) return 0;
    draining = 1;
    size_t made = 0;
    for (size_t budget = TIROL_AX_MAX_DRAIN; budget; budget--) {
        AXObserverRef o = NULL;
        if (obs) {
            if (!obs->zombie && obs->count) o = obs;
        } else {
            for (size_t k = 0; k < TIROL_AX_MAX_OBSERVERS; k++) {
                AXObserverRef c = observers[k];
                if (c && !c->zombie && c->count &&
                    (!o || c->ring[c->head].seq < o->ring[o->head].seq))
                    o = c;
            }
        }
        if (!o) break;
        made += deliver_one(o);
    }
    draining = 0;
    for (size_t k = 0; k < TIROL_AX_MAX_OBSERVERS; k++)
        if (observers[k] && observers[k]->zombie && observers[k]->h.refs == 0) observer_free(observers[k]);
    return made;
}

void TirolAXGetStats(TirolAXStats *out) {
    if (out) *out = stats;
}
