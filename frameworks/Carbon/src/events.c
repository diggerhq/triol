/* Carbon Event Manager subset: targets, handlers, hot keys (U18).
 * Original implementation. Single-threaded by contract (ports.h). */
#include <Carbon/Carbon.h>
#include "ports.h"
#include "rt.h"

#define MAX_TYPES 16

struct OpaqueEventTargetRef {
    struct OpaqueEventHandlerRef *handlers; /* most recently installed first */
    struct OpaqueEventTargetRef *parent;    /* where unhandled events go next */
};

struct OpaqueEventHandlerRef {
    struct OpaqueEventHandlerRef *next;
    EventTargetRef target;
    EventHandlerUPP proc;
    void *user;
    UInt32 ntypes;
    EventTypeSpec types[MAX_TYPES];
};

struct OpaqueEventRef {
    OSType cls;
    UInt32 kind;
    EventHotKeyID hk;
};

struct OpaqueEventHotKeyRef {
    struct OpaqueEventHotKeyRef *next;
    EventHotKeyID id;
    EventTargetRef target;
    uint64_t token;
};

static struct OpaqueEventTargetRef app_target;
static struct OpaqueEventTargetRef dispatcher_target = {NULL, &app_target};
static struct OpaqueEventHotKeyRef *hotkeys;
static uint64_t next_token = 1;
static UInt32 key_modifiers;
static UInt32 secure_input_count;

EventTargetRef GetApplicationEventTarget(void) { return &app_target; }
EventTargetRef GetEventDispatcherTarget(void) { return &dispatcher_target; }

static int valid_target(EventTargetRef t) { return t == &app_target || t == &dispatcher_target; }

/* Looks the pointer up without dereferencing it, so a removed (freed)
 * handler is rejected with paramErr. */
static int handler_live(EventHandlerRef ref)
{
    EventTargetRef targets[] = {&app_target, &dispatcher_target};
    for (int i = 0; ref && i < 2; i++)
        for (EventHandlerRef h = targets[i]->handlers; h; h = h->next)
            if (h == ref) return 1;
    return 0;
}

static int has_type(EventHandlerRef h, OSType cls, UInt32 kind)
{
    for (UInt32 i = 0; i < h->ntypes; i++)
        if (h->types[i].eventClass == cls && h->types[i].eventKind == kind) return 1;
    return 0;
}

OSStatus AddEventTypesToHandler(EventHandlerRef ref, UInt32 n, const EventTypeSpec *list)
{
    if (!handler_live(ref) || (n && list == NULL)) return paramErr;
    UInt32 add = 0;
    for (UInt32 i = 0; i < n; i++)
        if (!has_type(ref, list[i].eventClass, list[i].eventKind)) add++;
    if (ref->ntypes + add > MAX_TYPES) return paramErr; /* checked before any change */
    for (UInt32 i = 0; i < n; i++)
        if (!has_type(ref, list[i].eventClass, list[i].eventKind)) ref->types[ref->ntypes++] = list[i];
    return noErr;
}

OSStatus RemoveEventTypesFromHandler(EventHandlerRef ref, UInt32 n, const EventTypeSpec *list)
{
    if (!handler_live(ref) || (n && list == NULL)) return paramErr;
    for (UInt32 i = 0; i < n; i++)
        for (UInt32 j = 0; j < ref->ntypes; j++)
            if (ref->types[j].eventClass == list[i].eventClass &&
                ref->types[j].eventKind == list[i].eventKind) {
                ref->types[j] = ref->types[--ref->ntypes];
                break;
            }
    return noErr;
}

OSStatus InstallEventHandler(EventTargetRef target, EventHandlerUPP proc, UInt32 n,
                             const EventTypeSpec *list, void *user, EventHandlerRef *out)
{
    if (!valid_target(target) || proc == NULL || n > MAX_TYPES || (n && list == NULL)) return paramErr;
    EventHandlerRef h = calloc(1, sizeof *h);
    if (h == NULL) return eventInternalErr;
    h->target = target;
    h->proc = proc;
    h->user = user;
    h->next = target->handlers;
    target->handlers = h;
    AddEventTypesToHandler(h, n, list);
    if (out) *out = h;
    return noErr;
}

OSStatus RemoveEventHandler(EventHandlerRef ref)
{
    if (!handler_live(ref)) return paramErr;
    struct OpaqueEventTargetRef *t = ref->target;
    for (EventHandlerRef *p = &t->handlers; *p; p = &(*p)->next)
        if (*p == ref) {
            *p = ref->next;
            break;
        }
    free(ref);
    return noErr;
}

OSType GetEventClass(EventRef e) { return e ? e->cls : 0; }
UInt32 GetEventKind(EventRef e) { return e ? e->kind : 0; }

OSStatus GetEventParameter(EventRef e, EventParamName name, EventParamType want,
                           EventParamType *actual, ByteCount size, ByteCount *actual_size, void *data)
{
    if (e == NULL) return paramErr;
    if (e->cls != kEventClassKeyboard || name != kEventParamDirectObject) return eventParameterNotFoundErr;
    if (want != typeEventHotKeyID && want != TIROL_FOURCC('*', '*', '*', '*')) return paramErr;
    if (actual) *actual = typeEventHotKeyID;
    if (actual_size) *actual_size = sizeof e->hk;
    if (data) {
        if (size < sizeof e->hk) return paramErr;
        memcpy(data, &e->hk, sizeof e->hk);
    }
    return noErr;
}

/* Send to target: handlers newest first, until one returns other than
 * eventNotHandledErr; an unhandled event continues to the parent target. */
static OSStatus send_event(EventTargetRef t, EventRef e)
{
    for (; t; t = t->parent) {
        EventHandlerRef h = t->handlers;
        while (h) {
            EventHandlerRef next = h->next; /* handler may remove itself */
            if (has_type(h, e->cls, e->kind)) {
                OSStatus st = h->proc(NULL, e, h->user);
                if (st != eventNotHandledErr) return st;
            }
            h = next;
        }
    }
    return eventNotHandledErr;
}

OSStatus RegisterEventHotKey(UInt32 key_code, UInt32 mods, EventHotKeyID id, EventTargetRef target,
                             OptionBits options, EventHotKeyRef *out)
{
    (void)options; /* exclusivity is the server's default; other options ignored */
    if (!valid_target(target) || out == NULL || key_code > 0x7f) return paramErr;
    EventHotKeyRef k = calloc(1, sizeof *k);
    if (k == NULL) return eventInternalErr;
    k->id = id;
    k->target = target;
    k->token = next_token++;
    int r = tirol_hotkey_server_register(key_code, mods & (cmdKey | shiftKey | optionKey | controlKey), k->token);
    if (r != TIROL_HK_OK) {
        free(k);
        return r == TIROL_HK_EXISTS ? eventHotKeyExistsErr : eventInternalErr;
    }
    k->next = hotkeys;
    hotkeys = k;
    *out = k;
    return noErr;
}

OSStatus UnregisterEventHotKey(EventHotKeyRef ref)
{
    for (EventHotKeyRef *p = &hotkeys; *p; p = &(*p)->next)
        if (*p == ref) {
            *p = ref->next;
            tirol_hotkey_server_unregister(ref->token);
            free(ref);
            return noErr;
        }
    return eventHotKeyInvalidErr;
}

void tirol_carbon_hotkey_event(uint64_t token, int pressed)
{
    for (EventHotKeyRef k = hotkeys; k; k = k->next)
        if (k->token == token) {
            struct OpaqueEventRef e = {kEventClassKeyboard,
                                       pressed ? kEventHotKeyPressed : kEventHotKeyReleased, k->id};
            send_event(k->target, &e);
            return;
        }
    /* A stale token (unregistered while in flight) is dropped. */
}

/* NSEvent device-independent modifier bits (X04 rules). */
#define NS_CAPS 0x10000u
#define NS_SHIFT 0x20000u
#define NS_CONTROL 0x40000u
#define NS_OPTION 0x80000u
#define NS_COMMAND 0x100000u

uint32_t tirol_carbon_hotkey_mods(uint64_t f)
{
    UInt32 m = 0;
    if (f & NS_SHIFT) m |= shiftKey;
    if (f & NS_CONTROL) m |= controlKey;
    if (f & NS_OPTION) m |= optionKey;
    if (f & NS_COMMAND) m |= cmdKey;
    return m;
}

void tirol_carbon_modifier_flags(uint64_t f)
{
    key_modifiers = tirol_carbon_hotkey_mods(f) | ((f & NS_CAPS) ? alphaLock : 0);
}

UInt32 GetCurrentKeyModifiers(void) { return key_modifiers; }
Boolean IsSecureEventInputEnabled(void) { return secure_input_count > 0; }
OSStatus EnableSecureEventInput(void)
{
    if (secure_input_count == UINT32_MAX) return paramErr;
    secure_input_count++;
    return noErr;
}
OSStatus DisableSecureEventInput(void)
{
    if (secure_input_count == 0) return paramErr;
    secure_input_count--;
    return noErr;
}

/* Keyboard type for UCKeyTranslate callers; 40 is an ANSI type (unverified
 * against a Mac, see README). */
UInt8 LMGetKbdType(void) { return 40; }

OSStatus CopySymbolicHotKeys(CFArrayRef *out)
{
    if (out) *out = NULL;
    tirol_unsupported("copysymbolichotkeys");
    return unimpErr;
}
OSStatus PushSymbolicHotKeyMode(OptionBits options, void **out)
{
    (void)options;
    if (out) *out = NULL;
    tirol_unsupported("pushsymbolichotkeymode");
    return unimpErr;
}
void PopSymbolicHotKeyMode(void *token)
{
    (void)token;
    tirol_unsupported("popsymbolichotkeymode");
}
