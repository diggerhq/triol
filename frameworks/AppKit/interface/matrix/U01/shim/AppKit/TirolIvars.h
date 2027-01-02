// U01 adoption shim: U01's instance variables for the public classes, fed to
// the U01-3 headers through the TIROL_IVARS_<Class> hook (see AppKitDefines.h).
// Same fields as worker/U01 265783f Core.h.
@class NSResponder, NSView, NSWindow;
#define TIROL_IVARS_NSEvent \
    NSPoint location;       \
    NSWindow *target;       \
    NSUInteger kind;
#define TIROL_IVARS_NSResponder \
    NSResponder *next;
#define TIROL_IVARS_NSView    \
    NSRect frame;             \
    NSView *parent;           \
    NSWindow *owner;          \
    NSView *children[32];     \
    unsigned count;           \
    BOOL backed;
#define TIROL_IVARS_NSWindow  \
    NSRect frame;             \
    NSUInteger style;         \
    NSInteger level;          \
    NSView *content;          \
    NSResponder *first;       \
    NSWindow *sheet, *host;
#define TIROL_IVARS_NSApplication \
    NSWindow *windows[32];        \
    unsigned count;               \
    NSWindow *key, *main;         \
    NSRect damage;                \
    BOOL running, painting;
