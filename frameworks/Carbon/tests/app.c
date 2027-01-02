/* The test app: a Carbon client that registers a global hot key, handles
 * it through InstallEventHandler and reads the current input source. It
 * reads a script on stdin: X04 keyboard records (t=...) are injected into
 * the stub server; other lines are commands (see tests/input.txt). */
#include <Carbon/Carbon.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "server.h"
#include "../src/ports.h"

static EventHotKeyRef keys[8];
static EventHotKeyID ids[8];
static int nkeys;
static EventHandlerRef dispatcher_handler, app_handler;
static TISInputSourceRef saved;

static void fourcc(OSType v, char out[5])
{
    for (int i = 0; i < 4; i++) out[i] = (char)(v >> (24 - 8 * i));
    out[4] = 0;
}

static OSStatus on_dispatcher(EventHandlerCallRef call, EventRef e, void *user)
{
    (void)call;
    (void)user;
    EventHotKeyID id;
    if (GetEventParameter(e, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof id, NULL, &id)) return eventInternalErr;
    printf("dispatcher passes kind=%u id=%u\n", GetEventKind(e), id.id);
    return eventNotHandledErr;
}

static OSStatus on_app(EventHandlerCallRef call, EventRef e, void *user)
{
    (void)call;
    EventHotKeyID id;
    EventParamType type = 0;
    ByteCount size = 0;
    OSStatus st = GetEventParameter(e, kEventParamDirectObject, typeEventHotKeyID, &type, sizeof id, &size, &id);
    if (st) return st;
    char sig[5], cls[5];
    fourcc(id.signature, sig);
    fourcc(GetEventClass(e), cls);
    printf("app hotkey %s class=%s sig=%s id=%u size=%u mods=0x%x focus=%s tag=%s\n",
           GetEventKind(e) == kEventHotKeyPressed ? "pressed" : "released", cls, sig, id.id, size,
           GetCurrentKeyModifiers(), server_focus, (const char *)user);
    return noErr;
}

static UInt32 parse_mods(const char *s)
{
    UInt32 m = 0;
    if (strstr(s, "cmd")) m |= cmdKey;
    if (strstr(s, "shift")) m |= shiftKey;
    if (strstr(s, "option")) m |= optionKey;
    if (strstr(s, "control")) m |= controlKey;
    return m;
}

static void show(TISInputSourceRef src, const char *label)
{
    char id[64] = "-", name[64] = "-", cat[64] = "-", type[64] = "-";
    CFStringRef v;
    if ((v = TISGetInputSourceProperty(src, kTISPropertyInputSourceID))) CFStringGetCString(v, id, sizeof id, kCFStringEncodingUTF8);
    if ((v = TISGetInputSourceProperty(src, kTISPropertyLocalizedName))) CFStringGetCString(v, name, sizeof name, kCFStringEncodingUTF8);
    if ((v = TISGetInputSourceProperty(src, kTISPropertyInputSourceCategory))) CFStringGetCString(v, cat, sizeof cat, kCFStringEncodingUTF8);
    if ((v = TISGetInputSourceProperty(src, kTISPropertyInputSourceType))) CFStringGetCString(v, type, sizeof type, kCFStringEncodingUTF8);
    CFTypeRef sel = TISGetInputSourceProperty(src, kTISPropertyInputSourceIsSelected);
    printf("%s id=%s name=%s category=%s type=%s selected=%d ascii=%d mode=%s\n", label, id, name, cat, type,
           sel == kCFBooleanTrue,
           TISGetInputSourceProperty(src, kTISPropertyInputSourceIsASCIICapable) == kCFBooleanTrue,
           TISGetInputSourceProperty(src, kTISPropertyInputModeID) ? "set" : "none");
}

static void call_unsupported(const char *what)
{
    TISInputSourceRef cur = TISCopyCurrentKeyboardInputSource();
    void *out = NULL;
    OSStatus st = 0;
    if (!strcmp(what, "copysymbolichotkeys")) st = CopySymbolicHotKeys((CFArrayRef *)&out);
    else if (!strcmp(what, "pushsymbolichotkeymode")) st = PushSymbolicHotKeyMode(0, &out);
    else if (!strcmp(what, "popsymbolichotkeymode")) PopSymbolicHotKeyMode(NULL);
    else if (!strcmp(what, "tiscopyinputsourceforlanguage")) out = (void *)TISCopyInputSourceForLanguage(NULL);
    else if (!strcmp(what, "tiscreateinputsourcelist")) out = (void *)TISCreateInputSourceList(NULL, 0);
    else if (!strcmp(what, "ktispropertyunicodekeylayoutdata")) out = TISGetInputSourceProperty(cur, kTISPropertyUnicodeKeyLayoutData);
    else if (!strcmp(what, "ktispropertyiconref")) out = TISGetInputSourceProperty(cur, kTISPropertyIconRef);
    else { printf("unknown call %s\n", what); exit(2); }
    CFRelease(cur);
    printf("call %s status=%d result=%s\n", what, (int)st, out ? "set" : "null");
}

int main(void)
{
    static const EventTypeSpec hot[] = {{kEventClassKeyboard, kEventHotKeyPressed},
                                        {kEventClassKeyboard, kEventHotKeyReleased}};
    OSStatus st = InstallEventHandler(GetApplicationEventTarget(), NewEventHandlerUPP(on_app), 1, hot, "app", &app_handler);
    printf("install app status=%d\n", (int)st);
    st = AddEventTypesToHandler(app_handler, 2, hot); /* adds only the missing released kind */
    printf("add types status=%d\n", (int)st);
    st = InstallEventHandler(GetEventDispatcherTarget(), on_dispatcher, 1, hot, NULL, &dispatcher_handler);
    printf("install dispatcher status=%d\n", (int)st);

    char line[256];
    while (fgets(line, sizeof line, stdin)) {
        line[strcspn(line, "\r\n#")] = 0;
        char a[64], b[64], c[64], d[64], e[64];
        int n = sscanf(line, "%63s %63s %63s %63s %63s", a, b, c, d, e);
        if (n <= 0) continue;
        if (!strncmp(a, "t=", 2)) {
            if (server_inject(line)) { printf("bad record: %s\n", line); return 2; }
        } else if (!strcmp(a, "focus") && n == 2) {
            server_focus = !strcmp(b, "app") ? "app" : "editor";
        } else if (!strcmp(a, "layout") && n == 2) {
            printf("user selects layout %s status=%d\n", b, tirol_input_layout_select(atoi(b)));
        } else if (!strcmp(a, "other") && n == 3) {
            printf("editor claims k=%s %s status=%d\n", b, c, server_register_other((uint32_t)strtoul(b, NULL, 16), parse_mods(c)));
        } else if (!strcmp(a, "register") && n == 5) {
            EventHotKeyID id = {TIROL_FOURCC(d[0], d[1], d[2], d[3]), (UInt32)atoi(e)};
            EventHotKeyRef ref = NULL;
            st = RegisterEventHotKey((UInt32)strtoul(b, NULL, 16), parse_mods(c), id, GetEventDispatcherTarget(), 0, &ref);
            printf("register k=%s %s %s/%s status=%d\n", b, c, d, e, (int)st);
            if (st == noErr && nkeys < 8) { keys[nkeys] = ref; ids[nkeys++] = id; }
        } else if (!strcmp(a, "unregister") && n == 2) {
            for (int i = 0; i < nkeys; i++)
                if (ids[i].id == (UInt32)atoi(b) && keys[i]) {
                    printf("unregister %s status=%d\n", b, (int)UnregisterEventHotKey(keys[i]));
                    printf("unregister %s again status=%d\n", b, (int)UnregisterEventHotKey(keys[i]));
                    keys[i] = NULL;
                }
        } else if (!strcmp(a, "source")) {
            TISInputSourceRef s = TISCopyCurrentKeyboardInputSource();
            show(s, "current");
            CFRelease(s);
        } else if (!strcmp(a, "save")) {
            saved = TISCopyCurrentKeyboardLayoutInputSource();
            show(saved, "saved");
        } else if (!strcmp(a, "saved") && saved) {
            show(saved, "saved");
        } else if (!strcmp(a, "restore")) {
            printf("select saved status=%d\n", (int)TISSelectInputSource(saved));
            printf("select null status=%d\n", (int)TISSelectInputSource(NULL));
        } else if (!strcmp(a, "secure") && n == 2) {
            st = !strcmp(b, "on") ? EnableSecureEventInput() : DisableSecureEventInput();
            printf("secure %s status=%d enabled=%d\n", b, (int)st, IsSecureEventInputEnabled());
        } else if (!strcmp(a, "drop-dispatcher")) {
            printf("remove dispatcher status=%d\n", (int)RemoveEventHandler(dispatcher_handler));
            printf("remove again status=%d\n", (int)RemoveEventHandler(dispatcher_handler));
        } else if (!strcmp(a, "drop-released")) {
            printf("remove released status=%d\n", (int)RemoveEventTypesFromHandler(app_handler, 1, &hot[1]));
        } else if (!strcmp(a, "kbdtype")) {
            printf("kbd type %u\n", LMGetKbdType());
        } else if (!strcmp(a, "call") && n == 2) {
            call_unsupported(b);
        } else {
            printf("bad command: %s\n", line);
            return 2;
        }
        fflush(stdout);
    }
    if (saved) CFRelease(saved);
    printf("end\n");
    return 0;
}
