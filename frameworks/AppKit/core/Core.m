#import "Core.h"

@implementation U01Object
- (void)doesNotRecognizeSelector:(SEL)selector {
    (void)selector;
    U01Unsupported("appkit_selector");
}
@end

@implementation NSEvent
- (id)initWithType:(NSUInteger)t window:(NSWindow *)w location:(NSPoint)p {
    if ((self = [super init])) {
        kind = t;
        location = p;
        target = [(id)w retain];
    }
    return self;
}
- (NSUInteger)type { return kind; }
- (NSPoint)locationInWindow { return location; }
- (NSWindow *)window { return target; }
- (void)dealloc {
    [(id)target release];
    [super dealloc];
}
@end

@implementation NSResponder
- (NSResponder *)nextResponder { return next; }
- (void)setNextResponder:(NSResponder *)r {
    for (NSResponder *p = r; p; p = [p nextResponder])
        if (p == self) U01Unsupported("responder_cycle");
    next = r;
}
- (void)mouseDown:(NSEvent *)e { [next mouseDown:e]; }
- (void)keyDown:(NSEvent *)e { [next keyDown:e]; }
@end

static double low(double a, double b) { return a < b ? a : b; }
static double high(double a, double b) { return a > b ? a : b; }
static double right(NSRect r) { return r.origin.x + r.size.width; }
static double top(NSRect r) { return r.origin.y + r.size.height; }
static BOOL empty(NSRect r) { return r.size.width <= 0 || r.size.height <= 0; }
static NSRect box(double x, double y, double endX, double endY) {
    return (NSRect){{x, y}, {endX-x, endY-y}};
}
static NSRect clip(NSRect a, NSRect b) {
    return box(high(a.origin.x,b.origin.x), high(a.origin.y,b.origin.y),
               low(right(a),right(b)), low(top(a),top(b)));
}
static BOOL contains(NSRect r, NSPoint p) {
    return p.x >= r.origin.x && p.x < right(r) && p.y >= r.origin.y && p.y < top(r);
}
static NSPoint local(NSPoint p, NSRect r) {
    return (NSPoint){p.x - r.origin.x, p.y - r.origin.y};
}
static NSRect offset(NSRect r, NSPoint p) {
    r.origin.x += p.x;
    r.origin.y += p.y;
    return r;
}
static NSRect checked(NSRect r) {
    if (empty(r) || !(r.origin.x >= -1e7 && r.origin.y >= -1e7 &&
                      right(r) <= 1e7 && top(r) <= 1e7))
        U01Unsupported("appkit_geometry");
    return r;
}

@implementation NSScreen
+ (NSScreen *)mainScreen {
    static NSScreen *screen;
    if (!screen) screen = [[self alloc] init];
    return screen;
}
- (NSRect)frame { return checked(U01ScreenFrame()); }
@end

@implementation NSCursor
+ (NSCursor *)arrowCursor {
    static NSCursor *arrow;
    if (!arrow) arrow = [[self alloc] init];
    return arrow;
}
+ (NSCursor *)crosshairCursor {
    static NSCursor *cross;
    if (!cross) {
        cross = [[self alloc] init];
        cross->shape = 1;
    }
    return cross;
}
- (void)set { U01SetCursor(shape); }
@end

static NSGraphicsContext *current;
@implementation NSGraphicsContext
+ (NSGraphicsContext *)currentContext { return current; }
- (void *)CGContext { return port; }
- (void)begin:(NSPoint)origin clip:(NSRect)rect layer:(id)layer {
    port = U01Begin(origin, rect, layer);
    if (!port) U01Unsupported("appkit_context");
    current = self;
}
- (void)finish {
    current = nil;
    U01End(port);
    port = 0;
}
@end

@interface NSApplication (Private)
- (void)invalidate:(NSRect)rect;
- (void)front:(NSWindow *)w;
- (void)remove:(NSWindow *)w;
- (BOOL)visible:(NSWindow *)w;
@end

static NSApplication *app;

@implementation NSView
- (id)initWithFrame:(NSRect)rect {
    if ((self = [super init])) frame = checked(rect);
    return self;
}
- (NSRect)frame { return frame; }
- (NSView *)superview { return parent; }
- (NSWindow *)window { return parent ? [parent window] : owner; }
- (void)rootOf:(NSWindow *)w {
    owner = w;
    [self setNextResponder:w];
}
- (void)addSubview:(NSView *)child {
    if (!child || child->parent || child->owner || count == 32)
        U01Unsupported("appkit_subview");
    for (NSView *v = self; v; v = v->parent)
        if (v == child) U01Unsupported("appkit_view_cycle");
    [child setNextResponder:self];
    child->parent = self;
    children[count++] = [child retain];
    [self setNeedsDisplayInRect:child->frame];
}
- (NSView *)hitTest:(NSPoint)p {
    if (!contains(frame,p)) return nil;
    for (unsigned i = count; i; --i) {
        NSView *hit = [children[i-1] hitTest:local(p,frame)];
        if (hit) return hit;
    }
    return self;
}
- (void)setNeedsDisplayInRect:(NSRect)rect {
    if (empty(rect)) return;
    NSRect dirty = clip(offset(checked(rect),frame.origin),frame);
    if (empty(dirty)) return;
    if (parent) [parent setNeedsDisplayInRect:dirty];
    else if (owner) [app invalidate:offset(dirty,[owner frame].origin)];
}
- (void)setWantsLayer:(BOOL)flag {
    if (backed == flag) return;
    if (backed) U01DropLayer(self);
    backed = flag;
    [self setNeedsDisplayInRect:(NSRect){{0,0}, frame.size}];
}
- (BOOL)wantsLayer { return backed; }
- (void)drawRect:(NSRect)dirty { (void)dirty; }
- (void)paint:(NSRect)damage origin:(NSPoint)origin {
    NSRect bounds = offset(frame,origin);
    NSRect dirty = clip(damage,bounds);
    if (empty(dirty)) return;
    NSGraphicsContext *ctx = [[NSGraphicsContext alloc] init];
    [ctx begin:bounds.origin clip:dirty layer:backed ? self : nil];
    [self drawRect:(NSRect){local(dirty.origin,bounds),dirty.size}];
    [ctx finish];
    [ctx release];
    for (unsigned i = 0; i < count; i++)
        [children[i] paint:dirty origin:bounds.origin];
}
- (void)dealloc {
    if (backed) U01DropLayer(self);
    for (unsigned i = 0; i < count; i++) {
        children[i]->parent = nil;
        [children[i] setNextResponder:nil];
        [children[i] release];
    }
    [super dealloc];
}
@end

@implementation NSWindow
- (id)initWithContentRect:(NSRect)r styleMask:(NSUInteger)s
                  backing:(NSUInteger)b defer:(BOOL)d {
    if (s > U01Titled || b != 2 || d) U01Unsupported("appkit_window");
    if ((self = [super init])) {
        frame = checked(r);
        style = s;
        content = [[NSView alloc] initWithFrame:(NSRect){{0,0}, r.size}];
        [content rootOf:self];
        first = self;
        [self setNextResponder:[NSApplication sharedApplication]];
    }
    return self;
}
- (NSUInteger)styleMask { return style; }
- (NSRect)frame { return frame; }
- (NSView *)contentView { return content; }
- (NSInteger)level { return level; }
- (void)setLevel:(NSInteger)value {
    if (host || sheet) U01Unsupported("appkit_sheet_level");
    level = value;
    if ([app visible:self]) [app front:self];
}
- (BOOL)makeFirstResponder:(NSResponder *)r {
    if (!r) r = self;
    NSResponder *p = r;
    while (p && p != self) p = [p nextResponder];
    if (!p) return NO;
    if (r != self) [r retain];
    if (first != self) [first release];
    first = r;
    return YES;
}
- (NSResponder *)firstResponder { return first; }
- (void)makeKeyAndOrderFront:(id)sender {
    (void)sender;
    [app front:self];
    if (sheet) [app front:sheet];
}
- (BOOL)isKeyWindow { return [app keyWindow] == self; }
- (BOOL)isMainWindow { return [app mainWindow] == self; }
- (void)sendEvent:(NSEvent *)event {
    if (sheet) return;
    if ([event type] == U01MouseDown)
        [[content hitTest:[event locationInWindow]] mouseDown:event];
    else if ([event type] == U01KeyDown) [first keyDown:event];
    else U01Unsupported("appkit_event");
}
- (NSWindow *)attachedSheet { return sheet; }
- (NSWindow *)sheetParent { return host; }
- (void)attachSheet:(NSWindow *)child {
    if (!child || child == self || sheet || host || child->sheet || child->host ||
        ![app visible:self] || [app visible:child] || child->level != level)
        U01Unsupported("appkit_sheet");
    sheet = child;
    child->host = self;
    [self makeKeyAndOrderFront:nil];
}
- (void)endSheet:(NSWindow *)child {
    if (!child || child != sheet) U01Unsupported("appkit_sheet");
    child->host = nil;
    sheet = nil;
    [app remove:child];
    [app front:self];
}
- (void)dealloc {
    if (first != self) [first release];
    [content rootOf:nil];
    [content release];
    [super dealloc];
}
@end

@implementation NSApplication
+ (NSApplication *)sharedApplication {
    if (!app) app = [[self alloc] init];
    return app;
}
- (NSWindow *)keyWindow { return key; }
- (NSWindow *)mainWindow { return main; }
- (BOOL)visible:(NSWindow *)w {
    for (unsigned i = 0; i < count; i++)
        if (windows[i] == w) return YES;
    return NO;
}
- (void)invalidate:(NSRect)rect {
    NSRect r = clip(rect,[[NSScreen mainScreen] frame]);
    if (empty(r)) return;
    damage = empty(damage) ? r :
        box(low(damage.origin.x,r.origin.x), low(damage.origin.y,r.origin.y),
            high(right(damage),right(r)), high(top(damage),top(r)));
}
- (void)remove:(NSWindow *)w {
    if (painting) U01Unsupported("appkit_order_in_draw");
    for (unsigned i = 0; i < count; i++) {
        if (windows[i] != w) continue;
        [self invalidate:[w frame]];
        --count;
        for (; i < count; i++) windows[i] = windows[i+1];
        windows[count] = nil;
        if (w == key) key = nil;
        if (w == main) main = nil;
        [w release];
        break;
    }
}
- (void)front:(NSWindow *)w {
    [w retain];
    [self remove:w];
    if (count == 32) U01Unsupported("appkit_windows");
    unsigned i = count++;
    while (i && [windows[i-1] level] > [w level]) {
        windows[i] = windows[i-1];
        --i;
    }
    windows[i] = w;
    if ([w styleMask] & U01Titled || [w sheetParent]) {
        key = w;
        main = [w sheetParent] ?: w;
    }
    [self invalidate:[w frame]];
}
- (void)updateWindows {
    if (painting) U01Unsupported("appkit_nested_draw");
    if (empty(damage)) return;
    painting = YES;
    NSRect redraw = damage;
    damage = (NSRect){0}; // Preserve invalidations raised by drawRect: for next turn.
    U01Clear(redraw);
    for (unsigned i = 0; i < count; i++) {
        NSWindow *w = windows[i];
        [[w contentView] paint:redraw origin:[w frame].origin];
    }
    U01Present(redraw);
    painting = NO;
}
- (void)sendEvent:(NSEvent *)event { [[event window] sendEvent:event]; }
- (void)stop:(id)sender { (void)sender; running = NO; }
- (void)run {
    if (running) U01Unsupported("appkit_nested_run");
    running = YES;
    [self updateWindows];
    U01Input input;
    while (running && U01Next(&input)) {
        NSWindow *w = key;
        NSPoint p = {0,0};
        if (input.type == U01MouseDown) {
            w = nil;
            if (!contains([[NSScreen mainScreen] frame],input.screen)) continue;
            for (unsigned i = count; i; --i) {
                if (contains([windows[i-1] frame],input.screen)) {
                    w = windows[i-1];
                    break;
                }
            }
            if (!w || [w attachedSheet]) continue;
            p = local(input.screen,[w frame]);
            if (w != key) [self front:w];
        } else if (input.type != U01KeyDown) U01Unsupported("appkit_event");
        if (w) {
            NSEvent *e = [[NSEvent alloc] initWithType:input.type window:w location:p];
            [self sendEvent:e];
            [e release];
        }
        [self updateWindows];
    }
    running = NO;
}
@end
