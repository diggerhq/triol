/* U21 Accessibility: AXUIElement client across processes, AXObserver, the
 * app-side endpoint that answers clients, and the shared pump. Original code.
 *
 * Trust is checked twice: the client refuses locally (kAXErrorAPIDisabled)
 * and the target app refuses any peer whose kernel-reported pid is not
 * trusted, on every request. A forged client therefore gains nothing.
 * Single-threaded: call everything from one thread (the run-loop thread). */
#include "Internal.h"

enum { MaxLinks = 8, MaxPending = 16, MaxRegs = 32, MaxServed = 8,
       MaxSubs = 32, NameMax = 32, ReplyTimeoutMs = 6000 };

typedef struct { int32_t pid; uint32_t id; } ElementData;
typedef struct { int32_t pid; AXObserverCallback callback; } ObserverData;

static CFTypeID elementType, observerType;

/* ---- client side ------------------------------------------------------ */

typedef struct {
    int pid; /* 0 = unused */
    uint32_t nextId;
    WireConn conn;
} Link;

typedef struct { int pid; uint32_t element; char name[NameMax]; } Pending;

typedef struct {
    AXObserverRef observer; /* borrowed; cleared by observer finalize */
    int pid;
    uint32_t element;
    char name[NameMax];
    void *refcon;
} Reg;

static Link links[MaxLinks];
static Pending pending[MaxPending];
static int pendingCount;
static Reg regs[MaxRegs];

static void observerFinalize(CFTypeRef o);

static void initTypes(void)
{
    if (!elementType) {
        elementType = __U21RegisterType("AXUIElement", 0);
        observerType = __U21RegisterType("AXObserver", observerFinalize);
    }
}

CFTypeID AXUIElementGetTypeID(void)
{
    initTypes();
    return elementType;
}

CFTypeID AXObserverGetTypeID(void)
{
    initTypes();
    return observerType;
}

int SelfTrusted(void) { return HIPortTrusted(HIPortSelfPid()) == 1; }

Boolean AXIsProcessTrusted(void) { return SelfTrusted(); }

/* No prompt UI exists; options (kAXTrustedCheckOptionPrompt) are ignored. */
Boolean AXIsProcessTrustedWithOptions(CFDictionaryRef options)
{
    (void)options;
    return SelfTrusted();
}

static AXUIElementRef newElement(int pid, uint32_t id)
{
    initTypes();
    CFTypeRef e = __U21CreateInstance(elementType, sizeof(ElementData));
    ElementData *d = __U21InstanceData(e);
    d->pid = pid;
    d->id = id;
    return (AXUIElementRef)e;
}

static const ElementData *elementData(AXUIElementRef e)
{
    initTypes();
    if (!e || CFGetTypeID(e) != elementType)
        return 0;
    return __U21InstanceData(e);
}

AXUIElementRef AXUIElementCreateApplication(pid_t pid)
{
    return pid > 0 ? newElement(pid, 0) : 0;
}

/* The system-wide element answers no attributes in this slice. */
AXUIElementRef AXUIElementCreateSystemWide(void) { return newElement(-1, 0); }

AXError AXUIElementGetPid(AXUIElementRef element, pid_t *pid)
{
    const ElementData *d = elementData(element);
    if (!d || !pid)
        return kAXErrorIllegalArgument;
    if (d->pid < 0)
        return kAXErrorInvalidUIElement;
    *pid = d->pid;
    return kAXErrorSuccess;
}

static Link *linkFor(int pid)
{
    Link *free = 0;
    for (int i = 0; i < MaxLinks; i++) {
        if (links[i].pid == pid && links[i].conn.handle >= 0)
            return &links[i];
        if (links[i].pid == pid || (!free && links[i].pid == 0))
            free = &links[i];
    }
    if (!free)
        return 0;
    int h = HIPortConnectApp(pid);
    if (h < 0)
        return 0;
    free->pid = pid;
    free->nextId = 1;
    WireOpen(&free->conn, h);
    return free;
}

static void queueNotification(int pid, char **f, int n)
{
    long long elem;
    char name[NameMax];
    if (n != 4 || !ParseDec(f[2], &elem) || elem < 0 || elem > 0xFFFFFFFFll ||
        ParseHexText(f[3], name, NameMax) <= 0)
        return; /* malformed notifications are dropped */
    if (pendingCount == MaxPending)
        return; /* overflow: oldest kept, newest dropped */
    pending[pendingCount].pid = pid;
    pending[pendingCount].element = (uint32_t)elem;
    StrCopy(pending[pendingCount].name, name, NameMax);
    pendingCount++;
}

/* Take every buffered line of a link; notifications are queued. If want is
 * nonzero, stop at the reply with that id and leave it split in f. */
static int drain(Link *k, uint32_t want, char line[WireMaxLine],
                 char *f[WireMaxFields], int timeoutMs)
{
    for (;;) {
        int r = want ? WireNext(&k->conn, line, timeoutMs)
                     : WireTake(&k->conn, line);
        if (r <= 0)
            return r;
        int n = Split(line, f);
        if (n < 2)
            continue;
        if (StrEq(f[1], "E")) {
            queueNotification(k->pid, f, n);
            continue;
        }
        long long id;
        if (want && StrEq(f[1], "R") && n >= 4 && ParseDec(f[2], &id) &&
            id == want)
            return n;
    }
}

/* Send a request and wait for its reply. Returns the AXError in the reply
 * (f[3]); fields from f[4] onwards carry the value. */
static AXError request(const ElementData *d, const char *op,
                       const char *text, char line[WireMaxLine],
                       char *f[WireMaxFields], int *count)
{
    if (!SelfTrusted())
        return kAXErrorAPIDisabled;
    if (d->pid < 0)
        return kAXErrorNotImplemented; /* system-wide element: not yet */
    Link *k = linkFor(d->pid);
    if (!k)
        return kAXErrorCannotComplete;
    uint32_t id = k->nextId++;
    if (!k->nextId)
        k->nextId = 1;
    WireLine l;
    LineStart(&l, op);
    LineDec(&l, id);
    LineDec(&l, d->id);
    if (text)
        LineHexText(&l, text, StrLen(text));
    if (!WireSend(&k->conn, &l)) {
        WireClose(&k->conn);
        return kAXErrorCannotComplete;
    }
    int n = drain(k, id, line, f, ReplyTimeoutMs);
    long long err;
    if (n < 4 || !ParseDec(f[3], &err))
        return kAXErrorCannotComplete;
    *count = n;
    return (AXError)err;
}

static AXError copyNames(AXUIElementRef element, const char *op,
                         CFArrayRef *out)
{
    const ElementData *d = elementData(element);
    if (!d || !out)
        return kAXErrorIllegalArgument;
    char line[WireMaxLine], *f[WireMaxFields];
    int n = 0;
    AXError e = request(d, op, 0, line, f, &n);
    if (e != kAXErrorSuccess)
        return e;
    if (n != 6 || !StrEq(f[4], "l"))
        return kAXErrorFailure;
    CFTypeRef items[HIAXMaxNames];
    int count = 0;
    char *p = f[5], name[NameMax];
    while (!StrEq(p, "-") && *p && count < HIAXMaxNames) {
        char *comma = p;
        while (*comma && *comma != ',')
            comma++;
        char end = *comma;
        *comma = 0;
        if (ParseHexText(p, name, NameMax) <= 0)
            break;
        items[count++] = MakeString(name);
        if (!end)
            break;
        p = comma + 1;
    }
    *out = CFArrayCreate(kCFAllocatorDefault, (const void **)items, count,
                         &kCFTypeArrayCallBacks);
    for (int i = 0; i < count; i++)
        CFRelease(items[i]);
    return kAXErrorSuccess;
}

AXError AXUIElementCopyAttributeNames(AXUIElementRef element,
                                      CFArrayRef *names)
{
    return copyNames(element, "L", names);
}

AXError AXUIElementCopyActionNames(AXUIElementRef element, CFArrayRef *names)
{
    return copyNames(element, "C", names);
}

AXError AXUIElementCopyAttributeValue(AXUIElementRef element,
                                      CFStringRef attribute, CFTypeRef *value)
{
    const ElementData *d = elementData(element);
    char attr[NameMax];
    if (!d || !value || !CString(attribute, attr, NameMax) || !attr[0])
        return kAXErrorIllegalArgument;
    char line[WireMaxLine], *f[WireMaxFields];
    int n = 0;
    AXError e = request(d, "Q", attr, line, f, &n);
    if (e != kAXErrorSuccess)
        return e;
    if (n != 6)
        return kAXErrorFailure;
    const char *kind = f[4], *v = f[5];
    if (StrEq(kind, "s")) {
        char text[HIAXMaxString + 1];
        if (ParseHexText(v, text, sizeof text) < 0)
            return kAXErrorFailure;
        *value = MakeString(text);
    } else if (StrEq(kind, "b")) {
        *value = StrEq(v, "1") ? kCFBooleanTrue : kCFBooleanFalse;
    } else if (StrEq(kind, "u") || StrEq(kind, "e")) {
        CFTypeRef items[HIAXMaxElements];
        int count = 0;
        char *p = (char *)v;
        while (!StrEq(p, "-") && count < HIAXMaxElements) {
            char *comma = p;
            while (*comma && *comma != ',')
                comma++;
            char end = *comma;
            *comma = 0;
            long long id;
            if (!ParseDec(p, &id) || id < 0 || id > 0xFFFFFFFFll)
                break;
            items[count++] = newElement(d->pid, (uint32_t)id);
            if (!end)
                break;
            p = comma + 1;
        }
        if (StrEq(kind, "u")) {
            if (count != 1) {
                for (int i = 0; i < count; i++)
                    CFRelease(items[i]);
                return kAXErrorFailure;
            }
            *value = items[0];
            return kAXErrorSuccess;
        }
        *value = CFArrayCreate(kCFAllocatorDefault, (const void **)items,
                               count, &kCFTypeArrayCallBacks);
        for (int i = 0; i < count; i++)
            CFRelease(items[i]);
    } else {
        return kAXErrorNoValue;
    }
    return kAXErrorSuccess;
}

AXError AXUIElementPerformAction(AXUIElementRef element, CFStringRef action)
{
    const ElementData *d = elementData(element);
    char name[NameMax];
    if (!d || !CString(action, name, NameMax) || !name[0])
        return kAXErrorIllegalArgument;
    char line[WireMaxLine], *f[WireMaxFields];
    int n = 0;
    return request(d, "P", name, line, f, &n);
}

/* ---- observers -------------------------------------------------------- */

static void observerFinalize(CFTypeRef o)
{
    for (int i = 0; i < MaxRegs; i++)
        if (regs[i].observer == (AXObserverRef)o)
            regs[i].observer = 0; /* remote side keeps a harmless subscription */
}

AXError AXObserverCreate(pid_t application, AXObserverCallback callback,
                         AXObserverRef *observer)
{
    if (application <= 0 || !callback || !observer)
        return kAXErrorIllegalArgument;
    if (!SelfTrusted())
        return kAXErrorAPIDisabled;
    initTypes();
    CFTypeRef o = __U21CreateInstance(observerType, sizeof(ObserverData));
    ObserverData *d = __U21InstanceData(o);
    d->pid = application;
    d->callback = callback;
    *observer = (AXObserverRef)o;
    return kAXErrorSuccess;
}

static const ObserverData *observerData(AXObserverRef o)
{
    initTypes();
    if (!o || CFGetTypeID(o) != observerType)
        return 0;
    return __U21InstanceData(o);
}

static Reg *findReg(AXObserverRef o, const ElementData *e, const char *name)
{
    for (int i = 0; i < MaxRegs; i++)
        if (regs[i].observer && regs[i].observer == o &&
            regs[i].pid == e->pid && regs[i].element == e->id &&
            StrEq(regs[i].name, name))
            return &regs[i];
    return 0;
}

AXError AXObserverAddNotification(AXObserverRef observer,
                                  AXUIElementRef element,
                                  CFStringRef notification, void *refcon)
{
    const ObserverData *o = observerData(observer);
    const ElementData *e = elementData(element);
    char name[NameMax];
    if (!o || !e || !CString(notification, name, NameMax) || !name[0])
        return kAXErrorIllegalArgument;
    if (e->pid != o->pid)
        return kAXErrorIllegalArgument;
    if (findReg(observer, e, name))
        return kAXErrorNotificationAlreadyRegistered;
    Reg *slot = 0;
    for (int i = 0; i < MaxRegs && !slot; i++)
        if (!regs[i].observer)
            slot = &regs[i];
    if (!slot)
        return kAXErrorFailure;
    char line[WireMaxLine], *f[WireMaxFields];
    int n = 0;
    AXError err = request(e, "A", name, line, f, &n);
    if (err != kAXErrorSuccess)
        return err;
    slot->observer = observer;
    slot->pid = e->pid;
    slot->element = e->id;
    StrCopy(slot->name, name, NameMax);
    slot->refcon = refcon;
    return kAXErrorSuccess;
}

AXError AXObserverRemoveNotification(AXObserverRef observer,
                                     AXUIElementRef element,
                                     CFStringRef notification)
{
    const ElementData *e = elementData(element);
    char name[NameMax];
    if (!observerData(observer) || !e || !CString(notification, name, NameMax))
        return kAXErrorIllegalArgument;
    Reg *r = findReg(observer, e, name);
    if (!r)
        return kAXErrorNotificationNotRegistered;
    r->observer = 0;
    for (int i = 0; i < MaxRegs; i++)
        if (regs[i].observer && regs[i].pid == e->pid &&
            regs[i].element == e->id && StrEq(regs[i].name, name))
            return kAXErrorSuccess; /* another observer still wants it */
    char line[WireMaxLine], *f[WireMaxFields];
    int n = 0;
    return request(e, "D", name, line, f, &n);
}

static int dispatchPending(void)
{
    int ran = 0;
    while (pendingCount) {
        Pending p = pending[0];
        for (int i = 1; i < pendingCount; i++)
            pending[i - 1] = pending[i];
        pendingCount--;
        for (int i = 0; i < MaxRegs; i++) {
            Reg r = regs[i];
            if (!r.observer || r.pid != p.pid || r.element != p.element ||
                !StrEq(r.name, p.name))
                continue;
            AXUIElementRef el = newElement(p.pid, p.element);
            CFStringRef name = MakeString(p.name);
            ((const ObserverData *)__U21InstanceData(r.observer))
                ->callback(r.observer, el, name, r.refcon);
            CFRelease(name);
            CFRelease(el);
            ran++;
        }
    }
    return ran;
}

/* ---- app side --------------------------------------------------------- */

typedef struct { WireConn conn; int pid; } Client;
typedef struct { int client; uint32_t element; char name[NameMax]; } Sub;

static const HIAXProvider *provider;
static int listener = -1;
static Client clients[MaxServed];
static Sub subs[MaxSubs];

int HIAXPublish(const HIAXProvider *p)
{
    if (provider || !p || !p->copy)
        return 0;
    for (int i = 0; i < MaxServed; i++)
        clients[i].conn.handle = -1;
    for (int i = 0; i < MaxSubs; i++)
        subs[i].client = -1;
    listener = HIPortListenApp();
    if (listener < 0)
        return 0;
    provider = p;
    return 1;
}

static void dropClient(int c)
{
    WireClose(&clients[c].conn);
    for (int i = 0; i < MaxSubs; i++)
        if (subs[i].client == c)
            subs[i].client = -1;
}

/* Reply "R <id> <err> <kind> <payload>"; payload "-" when absent. */
static void replyStart(WireLine *l, long long id, AXError err,
                       const char *kind)
{
    LineStart(l, "R");
    LineDec(l, id);
    LineDec(l, err);
    LineWord(l, kind);
    LineChar(l, ' ');
}

static void replySend(int c, WireLine *l)
{
    if (!WireSend(&clients[c].conn, l))
        dropClient(c);
}

static void reply(int c, long long id, AXError err)
{
    WireLine l;
    replyStart(&l, id, err, "n");
    LineChar(&l, '-');
    replySend(c, &l);
}

static void replyNames(int c, long long id, char names[][32], int k)
{
    WireLine l;
    replyStart(&l, id, kAXErrorSuccess, "l");
    if (!k)
        LineChar(&l, '-');
    for (int i = 0; i < k; i++) {
        names[i][31] = 0;
        if (i)
            LineChar(&l, ',');
        LineHexRaw(&l, names[i], StrLen(names[i]));
    }
    replySend(c, &l);
}

static void replyValue(int c, long long id, const HIAXValue *val)
{
    WireLine l;
    if (val->kind == HIAXString) {
        replyStart(&l, id, kAXErrorSuccess, "s");
        int n = 0;
        while (n < HIAXMaxString && val->string[n])
            n++;
        LineHexRaw(&l, val->string, n);
    } else if (val->kind == HIAXBool) {
        replyStart(&l, id, kAXErrorSuccess, "b");
        LineChar(&l, val->flag ? '1' : '0');
    } else if ((val->kind == HIAXElements && val->count >= 0 &&
                val->count <= HIAXMaxElements) ||
               (val->kind == HIAXElement && val->count == 1)) {
        replyStart(&l, id, kAXErrorSuccess,
                   val->kind == HIAXElement ? "u" : "e");
        if (!val->count)
            LineChar(&l, '-');
        for (int i = 0; i < val->count; i++) {
            if (i)
                LineChar(&l, ',');
            LineDecRaw(&l, val->elements[i]);
        }
    } else {
        reply(c, id, kAXErrorNoValue);
        return;
    }
    replySend(c, &l);
}

static AXError subscribe(int c, uint32_t e, const char *name, int add)
{
    int slot = -1;
    for (int i = 0; i < MaxSubs; i++) {
        if (subs[i].client == c && subs[i].element == e &&
            StrEq(subs[i].name, name)) {
            if (add)
                return kAXErrorSuccess; /* idempotent per connection */
            subs[i].client = -1;
            return kAXErrorSuccess;
        }
        if (slot < 0 && subs[i].client < 0)
            slot = i;
    }
    if (!add)
        return kAXErrorNotificationNotRegistered;
    if (slot < 0)
        return kAXErrorFailure;
    subs[slot].client = c;
    subs[slot].element = e;
    StrCopy(subs[slot].name, name, NameMax);
    return kAXErrorSuccess;
}

static void serve(int c, char *line)
{
    char *f[WireMaxFields];
    int n = Split(line, f);
    long long id, elem;
    if (n < 4 || !ParseDec(f[2], &id) || !ParseDec(f[3], &elem) || elem < 0 ||
        elem > 0xFFFFFFFFll) {
        dropClient(c); /* protocol violation */
        return;
    }
    /* Enforcement point: the peer pid comes from the kernel, not the wire. */
    if (HIPortTrusted(clients[c].pid) != 1) {
        reply(c, id, kAXErrorAPIDisabled);
        return;
    }
    const char *op = f[1];
    uint32_t e = (uint32_t)elem;
    char text[NameMax];
    int hasText = n == 5 && ParseHexText(f[4], text, NameMax) > 0;
    char names[HIAXMaxNames][32];
    if ((StrEq(op, "L") || StrEq(op, "C")) && n == 4) {
        int (*list)(void *, uint32_t, char[][32], int) =
            StrEq(op, "L") ? provider->names : provider->actions;
        int k = list ? list(provider->ctx, e, names, HIAXMaxNames) : 0;
        if (k < 0)
            reply(c, id, kAXErrorInvalidUIElement);
        else
            replyNames(c, id, names, k > HIAXMaxNames ? HIAXMaxNames : k);
    } else if (StrEq(op, "Q") && hasText) {
        HIAXValue val;
        val.kind = HIAXNone;
        val.count = 0;
        val.string[0] = 0;
        AXError err = provider->copy(provider->ctx, e, text, &val);
        if (err != kAXErrorSuccess)
            reply(c, id, err);
        else
            replyValue(c, id, &val);
    } else if (StrEq(op, "P") && hasText) {
        reply(c, id,
              provider->perform ? provider->perform(provider->ctx, e, text)
                                : kAXErrorActionUnsupported);
    } else if ((StrEq(op, "A") || StrEq(op, "D")) && hasText) {
        reply(c, id, subscribe(c, e, text, StrEq(op, "A")));
    } else {
        reply(c, id, kAXErrorIllegalArgument);
    }
}

void HIAXPostNotification(uint32_t element, const char *notification)
{
    if (!provider || StrLen(notification) >= NameMax)
        return;
    for (int i = 0; i < MaxSubs; i++) {
        int c = subs[i].client;
        if (c < 0 || subs[i].element != element ||
            !StrEq(subs[i].name, notification))
            continue;
        if (HIPortTrusted(clients[c].pid) != 1)
            continue; /* trust revoked: stay silent */
        WireLine l;
        LineStart(&l, "E");
        LineDec(&l, element);
        LineHexText(&l, notification, StrLen(notification));
        if (!WireSend(&clients[c].conn, &l))
            dropClient(c);
    }
}

static void acceptClient(void)
{
    int pid = -1;
    int h = HIPortAccept(listener, &pid);
    if (h < 0)
        return;
    for (int i = 0; i < MaxServed; i++)
        if (clients[i].conn.handle < 0) {
            WireOpen(&clients[i].conn, h);
            clients[i].pid = pid;
            return;
        }
    HIPortClose(h); /* full */
}

/* ---- pump ------------------------------------------------------------- */

static int serveBuffered(int c)
{
    int ran = 0;
    char line[WireMaxLine];
    while (clients[c].conn.handle >= 0 &&
           WireTake(&clients[c].conn, line) > 0) {
        serve(c, line);
        ran++;
    }
    return ran;
}

int HIServicesPump(int timeoutMs)
{
    char line[WireMaxLine];
    char *f[WireMaxFields];
    for (int i = 0; i < MaxLinks; i++)
        if (links[i].pid && links[i].conn.handle >= 0)
            drain(&links[i], 0, line, f, 0);
    int ran = dispatchPending() + EventsService(0);

    enum { Listener = 1, Served = 2, Linked = 3, Events = 4 };
    int handles[1 + MaxServed + MaxLinks + 1], what[1 + MaxServed + MaxLinks + 1],
        index[1 + MaxServed + MaxLinks + 1], n = 0;
    if (listener >= 0) {
        handles[n] = listener;
        what[n++] = Listener;
    }
    for (int i = 0; i < MaxServed; i++)
        if (provider && clients[i].conn.handle >= 0) {
            handles[n] = clients[i].conn.handle;
            what[n] = Served;
            index[n++] = i;
        }
    for (int i = 0; i < MaxLinks; i++)
        if (links[i].pid && links[i].conn.handle >= 0) {
            handles[n] = links[i].conn.handle;
            what[n] = Linked;
            index[n++] = i;
        }
    if (EventsHandle() >= 0) {
        handles[n] = EventsHandle();
        what[n++] = Events;
    }
    if (ran)
        timeoutMs = 0;
    int r = n ? HIPortWait(handles, n, timeoutMs) : -1;
    if (r < 0)
        return ran;
    if (what[r] == Listener) {
        acceptClient();
    } else if (what[r] == Served) {
        if (!WireFill(&clients[index[r]].conn))
            dropClient(index[r]);
        else
            ran += serveBuffered(index[r]);
    } else if (what[r] == Linked) {
        Link *k = &links[index[r]];
        if (!WireFill(&k->conn))
            WireClose(&k->conn);
        drain(k, 0, line, f, 0);
        ran += dispatchPending();
    } else {
        ran += EventsService(1);
    }
    return ran;
}

/* ---- known, not implemented ------------------------------------------ */

AXError AXUIElementSetAttributeValue(AXUIElementRef e, CFStringRef a,
                                     CFTypeRef v)
{
    (void)e, (void)a, (void)v;
    HIPortUnsupported("ax_setattributevalue");
}

AXError AXUIElementCopyElementAtPosition(AXUIElementRef app, float x,
                                         float y, AXUIElementRef *out)
{
    (void)app, (void)x, (void)y, (void)out;
    HIPortUnsupported("ax_copyelementatposition");
}

AXError AXUIElementCopyParameterizedAttributeValue(AXUIElementRef e,
                                                   CFStringRef a,
                                                   CFTypeRef p, CFTypeRef *v)
{
    (void)e, (void)a, (void)p, (void)v;
    HIPortUnsupported("ax_copyparameterizedattribute");
}

AXError AXUIElementSetMessagingTimeout(AXUIElementRef e, float seconds)
{
    (void)e, (void)seconds;
    HIPortUnsupported("ax_setmessagingtimeout");
}

AXError AXObserverAddNotificationAndCheckRemote(AXObserverRef o,
                                                AXUIElementRef e,
                                                CFStringRef n, void *r)
{
    (void)o, (void)e, (void)n, (void)r;
    HIPortUnsupported("ax_addnotificationcheckremote");
}
