/* U21 Quartz events: CGEvent keyboard records, CGEventPost into the input
 * pipeline (X04) and CGEventTap registration and servicing. Original code.
 *
 * The event router (window server side, a stub under tests/) owns tap order
 * and delivery; this file only registers taps, answers each routed event
 * with the callback's verdict and posts synthetic events. Records use the
 * X04 line fields t= (type, decimal), k= (key code, hex) and f= (flags). */
#include "Internal.h"

enum { MaxTaps = 4 };

typedef struct {
    CGEventType type;
    uint32_t key;
    CGEventFlags flags;
} EventData;

typedef struct {
    uint32_t id; /* 0 = unused */
    CGEventTapCallBack callback;
    void *refcon;
    CGEventTapOptions options;
    int enabled;
    CFMachPortRef port;
} Tap;

static CFTypeID eventType, portType;
static WireConn router = { -1, 0, { 0 } };
static Tap taps[MaxTaps];
static uint32_t nextTap = 1;

static void portFinalize(CFTypeRef p);

static void initTypes(void)
{
    if (!eventType) {
        eventType = __U21RegisterType("CGEvent", 0);
        /* Stand-in for CFMachPort until CoreFoundation lands. */
        portType = __U21RegisterType("CFMachPort", portFinalize);
    }
}

CFTypeID CGEventGetTypeID(void)
{
    initTypes();
    return eventType;
}

static EventData *data(CGEventRef e)
{
    initTypes();
    if (!e || CFGetTypeID(e) != eventType)
        return 0;
    return __U21InstanceData(e);
}

static CGEventRef newEvent(CGEventType t, uint32_t key, CGEventFlags flags)
{
    initTypes();
    CGEventRef e = (CGEventRef)__U21CreateInstance(eventType, sizeof(EventData));
    EventData *d = __U21InstanceData(e);
    d->type = t;
    d->key = key;
    d->flags = flags;
    return e;
}

/* Sources are not modelled; every event carries the non-coalesced bit
 * 0x100 as X04 reports it for hardware events. */
CGEventRef CGEventCreateKeyboardEvent(CGEventSourceRef source, CGKeyCode key,
                                      bool keyDown)
{
    (void)source;
    return newEvent(keyDown ? kCGEventKeyDown : kCGEventKeyUp, key, 0x100);
}

CGEventType CGEventGetType(CGEventRef e)
{
    EventData *d = data(e);
    return d ? d->type : kCGEventNull;
}

void CGEventSetType(CGEventRef e, CGEventType t)
{
    EventData *d = data(e);
    if (d)
        d->type = t;
}

static _Noreturn void unsupportedField(void)
{
    HIPortUnsupported("cg_eventfield");
}

int64_t CGEventGetIntegerValueField(CGEventRef e, CGEventField field)
{
    EventData *d = data(e);
    if (field != kCGKeyboardEventKeycode)
        unsupportedField();
    return d ? d->key : 0;
}

void CGEventSetIntegerValueField(CGEventRef e, CGEventField field,
                                 int64_t value)
{
    EventData *d = data(e);
    if (field != kCGKeyboardEventKeycode)
        unsupportedField();
    if (d && value >= 0 && value <= 0xFFFF)
        d->key = (uint32_t)value;
}

CGEventFlags CGEventGetFlags(CGEventRef e)
{
    EventData *d = data(e);
    return d ? d->flags : 0;
}

void CGEventSetFlags(CGEventRef e, CGEventFlags flags)
{
    EventData *d = data(e);
    if (d)
        d->flags = flags;
}

static int connectRouter(void)
{
    if (router.handle >= 0)
        return 1;
    int h = HIPortConnectEvents();
    if (h < 0)
        return 0;
    WireOpen(&router, h);
    return 1;
}

int EventsHandle(void) { return router.handle; }

/* Posting is asynchronous and, as on macOS, fails silently. Only keyboard
 * records are carried in this slice. */
void CGEventPost(CGEventTapLocation location, CGEventRef event)
{
    EventData *d = data(event);
    if (!d || location > kCGAnnotatedSessionEventTap || !connectRouter())
        return;
    if (d->type != kCGEventKeyDown && d->type != kCGEventKeyUp &&
        d->type != kCGEventFlagsChanged)
        HIPortUnsupported("cg_post_nonkey");
    WireLine l;
    LineStart(&l, "I");
    LineDec(&l, location);
    LineEvent(&l, d->type, d->key, d->flags);
    if (!WireSend(&router, &l))
        WireClose(&router);
}

static Tap *tapFor(CFMachPortRef port)
{
    for (int i = 0; i < MaxTaps; i++)
        if (taps[i].id && taps[i].port == port)
            return &taps[i];
    return 0;
}

static void portFinalize(CFTypeRef p)
{
    Tap *t = tapFor((CFMachPortRef)p);
    if (!t)
        return;
    WireLine l;
    LineStart(&l, "U");
    LineDec(&l, t->id);
    WireSend(&router, &l);
    t->id = 0;
}

/* Replies to earlier routed events can arrive before our K; keep them. */
static int serviceLine(char *line);

CFMachPortRef CGEventTapCreate(CGEventTapLocation location,
                               CGEventTapPlacement place,
                               CGEventTapOptions options, CGEventMask mask,
                               CGEventTapCallBack callback, void *refcon)
{
    if (!callback || location > kCGAnnotatedSessionEventTap ||
        place > kCGTailAppendEventTap || options > kCGEventTapOptionListenOnly)
        return 0;
    if (!SelfTrusted()) /* accessibility trust gates taps */
        return 0;
    Tap *t = 0;
    for (int i = 0; i < MaxTaps && !t; i++)
        if (!taps[i].id)
            t = &taps[i];
    if (!t || !connectRouter())
        return 0;
    uint32_t id = nextTap++;
    WireLine l;
    LineStart(&l, "T");
    LineDec(&l, id);
    LineDec(&l, location);
    LineDec(&l, place);
    LineDec(&l, options);
    LineHexNum(&l, mask);
    if (!WireSend(&router, &l)) {
        WireClose(&router);
        return 0;
    }
    char line[WireMaxLine], copy[WireMaxLine];
    for (;;) {
        if (WireNext(&router, line, 6000) <= 0)
            return 0;
        for (int i = 0; i < WireMaxLine; i++)
            if (!(copy[i] = line[i]))
                break;
        char *f[WireMaxFields];
        long long rid, err;
        int n = Split(copy, f);
        if (n == 4 && StrEq(f[1], "K") && ParseDec(f[2], &rid) &&
            ParseDec(f[3], &err) && rid == id) {
            if (err)
                return 0; /* refused by the system */
            break;
        }
        serviceLine(line);
    }
    initTypes();
    CFMachPortRef port =
        (CFMachPortRef)__U21CreateInstance(portType, sizeof(uint32_t));
    *(uint32_t *)__U21InstanceData(port) = id;
    t->id = id;
    t->callback = callback;
    t->refcon = refcon;
    t->options = options;
    t->enabled = 1;
    t->port = port;
    return port;
}

void CGEventTapEnable(CFMachPortRef port, bool enable)
{
    Tap *t = tapFor(port);
    if (!t)
        return;
    t->enabled = enable;
    WireLine l;
    LineStart(&l, "X");
    LineDec(&l, t->id);
    LineDec(&l, enable ? 1 : 0);
    WireSend(&router, &l);
}

bool CGEventTapIsEnabled(CFMachPortRef port)
{
    Tap *t = tapFor(port);
    return t && t->enabled;
}

static Tap *tapById(long long id)
{
    for (int i = 0; i < MaxTaps; i++)
        if (taps[i].id && taps[i].id == id)
            return &taps[i];
    return 0;
}

/* V <seq> <tap> t= k= f=  ->  W <seq> pass t= k= f= | W <seq> drop
 * Z <tap> <type>          ->  callback(type, NULL), tap now disabled */
static int serviceLine(char *line)
{
    char *f[WireMaxFields];
    int n = Split(line, f);
    long long seq, id;
    if (n == 4 && StrEq(f[1], "Z") && ParseDec(f[2], &id)) {
        long long why;
        Tap *t = tapById(id);
        if (!t || !ParseDec(f[3], &why))
            return 0;
        t->enabled = 0;
        t->callback((CGEventTapProxy)t->port, (CGEventType)why, 0, t->refcon);
        return 1;
    }
    if (n != 7 || !StrEq(f[1], "V") || !ParseDec(f[2], &seq) ||
        !ParseDec(f[3], &id))
        return 0;
    uint32_t type, key;
    uint64_t flags;
    if (!ParseEvent(f + 4, &type, &key, &flags))
        return 0;
    Tap *t = tapById(id);
    CGEventRef in = newEvent(type, key, flags);
    CGEventRef out = in;
    int ran = 0;
    if (t && t->enabled) {
        out = t->callback((CGEventTapProxy)t->port, type, in, t->refcon);
        ran = 1;
        if (t->options == kCGEventTapOptionListenOnly)
            out = in;
    }
    WireLine l;
    LineStart(&l, "W");
    LineDec(&l, seq);
    EventData *d = data(out);
    if (!out) {
        LineWord(&l, "drop");
    } else {
        if (!d)
            d = data(in);
        LineWord(&l, "pass");
        LineEvent(&l, d->type, d->key, d->flags);
    }
    if (!WireSend(&router, &l))
        WireClose(&router);
    if (out && out != in)
        CFRelease(out); /* callback returned a new event it created */
    CFRelease(in);
    return ran;
}

int EventsService(int readable)
{
    if (router.handle < 0)
        return 0;
    if (readable && !WireFill(&router)) {
        WireClose(&router);
        return 0;
    }
    int ran = 0;
    char line[WireMaxLine];
    while (WireTake(&router, line) > 0)
        ran += serviceLine(line);
    return ran;
}

/* ---- known, not implemented ------------------------------------------ */

CFMachPortRef CGEventTapCreateForPid(pid_t pid, CGEventTapPlacement p,
                                     CGEventTapOptions o, CGEventMask m,
                                     CGEventTapCallBack cb, void *r)
{
    (void)pid, (void)p, (void)o, (void)m, (void)cb, (void)r;
    HIPortUnsupported("cg_eventtapcreateforpid");
}

void CGEventTapPostEvent(CGEventTapProxy proxy, CGEventRef event)
{
    (void)proxy, (void)event;
    HIPortUnsupported("cg_eventtappostevent");
}

void CGEventPostToPid(pid_t pid, CGEventRef event)
{
    (void)pid, (void)event;
    HIPortUnsupported("cg_eventposttopid");
}
