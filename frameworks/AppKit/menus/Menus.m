// Tirol AppKit menus (U06). Original implementation from public interface
// facts (selector names, modifier mask values, documented validation order).
// Single-threaded: all calls arrive on the main thread, like AppKit's.
#import "Menus.h"

static const NSUInteger KeyMods = NSEventModifierFlagShift | NSEventModifierFlagControl |
                                  NSEventModifierFlagOption | NSEventModifierFlagCommand;
static NSMenu *mainMenu, *servicesMenu;

static unsigned long Len(const char *s) { unsigned long n = 0; while (s && s[n]) n++; return n; }
static char Lower(char c) { return (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c; }
static BOOL Same(NSString *a, NSString *b, BOOL fold) {
    const char *x = a ? [a UTF8String] : "", *y = b ? [b UTF8String] : "";
    for (;; x++, y++) {
        if ((fold ? Lower(*x) : *x) != (fold ? Lower(*y) : *y)) return NO;
        if (!*x) return YES;
    }
}
static id Keep(id old, id new) { if (new) [new retain]; if (old) [old release]; return new; }

@implementation NSMenuItem
+ (NSMenuItem *)separatorItem {
    NSMenuItem *i = [[self alloc] initWithTitle:@"" action:(SEL)0 keyEquivalent:@""];
    i->separator = YES;
    i->enabled = NO;
    return i;
}
- (id)initWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k {
    title = Keep(nil, t ? t : @"");
    key = Keep(nil, k ? k : @"");
    action = a;
    mask = NSEventModifierFlagCommand;  // documented default
    enabled = YES;
    return self;
}
- (void)dealloc {
    [title release];
    [key release];
    if (submenu) { submenu->supermenu = nil; [submenu release]; }
    [super dealloc];
}
- (NSString *)title { return title; }
- (void)setTitle:(NSString *)t { title = Keep(title, t ? t : @""); U06MenusNeedUpdate(); }
- (SEL)action { return action; }
- (void)setAction:(SEL)a { action = a; }
- (id)target { return target; }
- (void)setTarget:(id)t { target = t; }
- (NSString *)keyEquivalent { return key; }
- (void)setKeyEquivalent:(NSString *)k { key = Keep(key, k ? k : @""); }
- (NSUInteger)keyEquivalentModifierMask { return mask; }
- (void)setKeyEquivalentModifierMask:(NSUInteger)m { mask = m & NSEventModifierFlagDeviceIndependentFlagsMask; }
- (BOOL)isEnabled { return enabled; }
- (void)setEnabled:(BOOL)e { enabled = e ? YES : NO; }
- (BOOL)isHidden { return hidden; }
- (void)setHidden:(BOOL)h { hidden = h ? YES : NO; }
- (BOOL)isSeparatorItem { return separator; }
- (NSInteger)tag { return tag; }
- (void)setTag:(NSInteger)t { tag = t; }
- (NSInteger)state { return state; }
- (void)setState:(NSInteger)s { state = s; }
- (BOOL)hasSubmenu { return submenu != nil; }
- (NSMenu *)submenu { return submenu; }
- (void)setSubmenu:(NSMenu *)m {
    if (m && m->supermenu && m != submenu) U06Unsupported("menu_shared_submenu");
    if (submenu) submenu->supermenu = nil;
    submenu = Keep(submenu, m);
    if (m) m->supermenu = owner;
}
- (NSMenu *)menu { return owner; }
- (void)setView:(id)view { (void)view; U06Unsupported("menu_item_view"); }
@end

// Enabled state for an autoenabling menu, in the documented order: items with
// a submenu are enabled; otherwise find the target (explicit, or nil-targeted
// through NSApp), then ask validateMenuItem:, then validateUserInterfaceItem:,
// else enabled because something responds.
static BOOL Validate(NSMenuItem *i) {
    if ([i isSeparatorItem]) return NO;
    if ([i hasSubmenu]) return YES;
    SEL a = [i action];
    if (!a) return NO;
    id t = [NSApp targetForAction:a to:[i target] from:i];
    if (!t) return NO;
    if ([t respondsToSelector:@selector(validateMenuItem:)])
        return [(id<NSMenuItemValidation>)t validateMenuItem:i] ? YES : NO;
    if ([t respondsToSelector:@selector(validateUserInterfaceItem:)])
        return [(id<NSUserInterfaceValidations>)t validateUserInterfaceItem:i] ? YES : NO;
    return YES;
}

static BOOL InServices(NSMenu *m) {
    for (; m; m = [m supermenu])
        if (m == servicesMenu) return YES;
    return NO;
}

// The one path by which any menu item sends its action.
static int Fire(NSMenuItem *i) {
    if (InServices([i menu]) || (servicesMenu && [i submenu] == servicesMenu)) U06Unsupported("menu_services");
    if ([[i menu] autoenablesItems]) [i setEnabled:Validate(i)];
    if (![i isEnabled]) return 0;  // U06-GUARD: a disabled item never fires
    return [NSApp sendAction:[i action] to:[i target] from:i] ? 1 : 0;
}

static BOOL Matches(NSMenuItem *i, NSEvent *e) {
    NSString *k = [i keyEquivalent];
    const char *s = [k UTF8String];
    if (!s[0]) return NO;
    NSUInteger want = [i keyEquivalentModifierMask] & KeyMods;
    if (!s[1] && s[0] >= 'A' && s[0] <= 'Z') want |= NSEventModifierFlagShift;
    if (([e modifierFlags] & KeyMods) != want) return NO;
    return Same(k, [e charactersIgnoringModifiers], YES);
}

@implementation NSMenu
+ (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v {
    static char buf[8192];
    char path[64];
    (void)v;
    if (!m) return;
    [m update];
    long n = U06Export(m, "context", buf, sizeof buf);
    if (n < 0) U06Unsupported("menu_overflow");
    if (!U06BarPopUp(buf, (unsigned long)n, [e locationInWindow], path, sizeof path)) return;
    NSMenu *cur = m;
    NSMenuItem *it = nil;
    for (const char *p = path; *p;) {
        NSInteger k = 0;
        if (*p < '0' || *p > '9') return;
        while (*p >= '0' && *p <= '9') k = k * 10 + (*p++ - '0');
        if (!cur || k >= [cur numberOfItems]) return;
        it = [cur itemAtIndex:k];
        if (*p == '.') { p++; cur = [it submenu]; } else if (*p) return;
    }
    if (it && ![it hasSubmenu]) Fire(it);
}
+ (void)setMenuBarVisible:(BOOL)visible { (void)visible; U06Unsupported("menu_bar_visible"); }
- (id)initWithTitle:(NSString *)t {
    title = Keep(nil, t ? t : @"");
    autoenables = YES;
    return self;
}
- (void)dealloc {
    while (count) [self removeItemAtIndex:count - 1];
    [title release];
    [super dealloc];
}
- (NSString *)title { return title; }
- (NSMenu *)supermenu { return supermenu; }
- (void)addItem:(NSMenuItem *)item { [self insertItem:item atIndex:count]; }
- (void)insertItem:(NSMenuItem *)item atIndex:(NSInteger)index {
    if (!item || item->owner) U06Unsupported("menu_item_reused");
    if (index < 0 || (NSUInteger)index > count) U06Unsupported("menu_index_range");
    if (count == U06MaxItems) U06Unsupported("menu_overflow");
    for (unsigned j = count; j > (unsigned)index; j--) items[j] = items[j - 1];
    items[index] = [item retain];
    count++;
    item->owner = self;
    if (item->submenu) item->submenu->supermenu = self;
}
- (NSMenuItem *)addItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k {
    NSMenuItem *i = [[NSMenuItem alloc] initWithTitle:t action:a keyEquivalent:k];
    [self addItem:i];
    [i release];
    return i;
}
- (void)removeItemAtIndex:(NSInteger)index {
    if (index < 0 || (NSUInteger)index >= count) U06Unsupported("menu_index_range");
    NSMenuItem *i = items[index];
    for (unsigned j = (unsigned)index; j + 1 < count; j++) items[j] = items[j + 1];
    count--;
    i->owner = nil;
    if (i->submenu) i->submenu->supermenu = nil;
    [i release];
}
- (void)removeItem:(NSMenuItem *)item {
    NSInteger k = [self indexOfItem:item];
    if (k != -1) [self removeItemAtIndex:k];
}
- (NSInteger)numberOfItems { return count; }
- (NSMenuItem *)itemAtIndex:(NSInteger)index {
    if (index < 0 || (NSUInteger)index >= count) U06Unsupported("menu_index_range");
    return items[index];
}
- (NSInteger)indexOfItem:(NSMenuItem *)item {
    for (unsigned j = 0; j < count; j++) if (items[j] == item) return j;
    return -1;
}
- (NSMenuItem *)itemWithTitle:(NSString *)t {
    for (unsigned j = 0; j < count; j++) if (Same([items[j] title], t, NO)) return items[j];
    return nil;
}
- (NSMenuItem *)itemWithTag:(NSInteger)t {
    for (unsigned j = 0; j < count; j++) if ([items[j] tag] == t) return items[j];
    return nil;
}
- (void)setSubmenu:(NSMenu *)m forItem:(NSMenuItem *)item { [item setSubmenu:m]; }
- (BOOL)autoenablesItems { return autoenables; }
- (void)setAutoenablesItems:(BOOL)flag { autoenables = flag ? YES : NO; }
- (void)update {
    for (unsigned j = 0; j < count; j++) {
        NSMenuItem *i = items[j];
        if (autoenables) [i setEnabled:Validate(i)];
        if ([i submenu] && [i submenu] != servicesMenu) [[i submenu] update];
    }
}
- (BOOL)performKeyEquivalent:(NSEvent *)e {
    if ([e type] != NSEventTypeKeyDown) return NO;
    for (unsigned j = 0; j < count; j++) {
        NSMenuItem *i = items[j];
        if ([i isHidden] || [i isSeparatorItem]) continue;
        if ([i submenu]) {
            if ([i submenu] != servicesMenu && [[i submenu] performKeyEquivalent:e]) return YES;
            continue;
        }
        if (Matches(i, e) && Fire(i)) return YES;
    }
    return NO;
}
- (void)performActionForItemAtIndex:(NSInteger)index { Fire([self itemAtIndex:index]); }
- (BOOL)popUpMenuPositioningItem:(NSMenuItem *)i atLocation:(NSPoint)p inView:(NSView *)v {
    (void)i; (void)p; (void)v;
    U06Unsupported("menu_popup_positioning");
}
@end

// ---- MB0 export ----

typedef struct { char *p; unsigned long n, cap; BOOL over; } Out;
static void Put(Out *o, const char *s) {
    for (; *s; s++) { if (o->n + 1 >= o->cap) { o->over = YES; return; } o->p[o->n++] = *s; }
}
static void Hex(Out *o, const char *s) {
    static const char d[] = "0123456789abcdef";
    char two[3] = {0, 0, 0};
    if (!*s) { Put(o, "-"); return; }
    for (; *s; s++) { two[0] = d[(unsigned char)*s >> 4]; two[1] = d[*s & 15]; Put(o, two); }
}
static void Num(Out *o, unsigned long v, unsigned base) {
    char b[24];
    int k = 23;
    b[k] = 0;
    do { b[--k] = "0123456789abcdef"[v % base]; v /= base; } while (v);
    Put(o, b + k);
}
static void Path(Out *o, const unsigned *path, unsigned depth) {
    for (unsigned d = 0; d < depth; d++) { if (d) Put(o, "."); Num(o, path[d], 10); }
}
static void Walk(Out *o, NSMenu *m, unsigned *path, unsigned depth) {
    if (depth == 8) { o->over = YES; return; }
    for (NSInteger j = 0; j < [m numberOfItems]; j++) {
        NSMenuItem *i = [m itemAtIndex:j];
        path[depth] = (unsigned)j;
        if ([i isHidden]) continue;
        if ([i isSeparatorItem]) { Put(o, "MB0 SEP "); Path(o, path, depth + 1); Put(o, "\n"); continue; }
        NSMenu *sub = [i submenu];
        NSString *t = [i title];
        if (sub && !Len([t UTF8String])) t = [sub title];
        Put(o, sub == servicesMenu && sub ? "MB0 SVC " : sub ? "MB0 MENU " : "MB0 ITEM ");
        Path(o, path, depth + 1);
        Put(o, [i isEnabled] ? " e " : " d ");
        if (!sub) {
            Hex(o, [[i keyEquivalent] UTF8String]);
            Put(o, " ");
            Num(o, Len([[i keyEquivalent] UTF8String]) ? [i keyEquivalentModifierMask] & KeyMods : 0, 16);
            Put(o, " ");
        }
        Hex(o, [t UTF8String]);
        Put(o, "\n");
        if (sub && sub != servicesMenu) Walk(o, sub, path, depth + 1);
    }
}
long U06Export(NSMenu *menu, const char *kind, char *out, unsigned long cap) {
    unsigned path[8];
    Out o = {out, 0, cap, NO};
    Put(&o, "MB0 BEGIN ");
    Put(&o, kind);
    Put(&o, "\n");
    if (menu) Walk(&o, menu, path, 0);
    Put(&o, "MB0 END\n");
    if (o.over || !cap) return -1;
    out[o.n] = 0;
    return (long)o.n;
}

// ---- NSApplication hooks and the shell side ----

static char published[8192];
static unsigned long publishedLen;

void U06MenusNeedUpdate(void) {
    static char buf[sizeof published];
    if (!mainMenu) return;
    [mainMenu update];
    long n = U06Export(mainMenu, "main", buf, sizeof buf);
    if (n < 0) U06Unsupported("menu_overflow");
    if ((unsigned long)n == publishedLen) {
        unsigned long j = 0;
        while (j < publishedLen && buf[j] == published[j]) j++;
        if (j == publishedLen) return;
    }
    for (long j = 0; j <= n; j++) published[j] = buf[j];
    publishedLen = (unsigned long)n;
    U06BarPublish(published, publishedLen);
}
void U06MainMenuChanged(NSMenu *menu) {
    mainMenu = menu;
    publishedLen = (unsigned long)-1;
    U06MenusNeedUpdate();
}
void U06ServicesMenuChanged(NSMenu *menu) {
    servicesMenu = menu;
    U06MenusNeedUpdate();
}
int U06MenuBarPerform(const char *path) {
    NSMenu *m = mainMenu;
    NSMenuItem *i = nil;
    const char *p = path;
    if (!m || !p || !*p) return -1;
    for (;;) {
        NSInteger k = 0;
        if (*p < '0' || *p > '9') return -1;
        while (*p >= '0' && *p <= '9') { k = k * 10 + (*p++ - '0'); if (k > 4096) return -1; }
        if (!m || k >= [m numberOfItems]) return -1;
        i = [m itemAtIndex:k];
        if (!*p) break;
        if (*p++ != '.') return -1;
        m = [i submenu];
        if (m && m == servicesMenu) U06Unsupported("menu_services");
    }
    if ([i submenu] == servicesMenu && servicesMenu) U06Unsupported("menu_services");
    if ([i hasSubmenu] || [i isHidden]) return 0;
    return Fire(i);
}
