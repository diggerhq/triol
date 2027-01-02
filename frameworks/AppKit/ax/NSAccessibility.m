// Tirol AppKit accessibility (U11). Original code, Apache-2.0. See NSAccessibility.h.
#import "NSAccessibility.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern Class objc_getClass(const char *);

// Host messages this file sends; the real AppKit (U01/U03) declares them.
@interface NSObject (TirolAXHost)
- (NSArray *)subviews;
- (id)superview;
- (id)window;
- (NSRect)frame;
- (BOOL)isFlipped;
- (BOOL)isHidden;
- (BOOL)isEnabled;
- (NSString *)stringValue;
- (NSString *)title;
- (NSInteger)state;
- (double)doubleValue;
- (double)minValue;
- (double)maxValue;
- (BOOL)isIndeterminate;
- (BOOL)isEditable;
- (BOOL)isBezeled;
- (void)performClick:(id)sender;
- (id)contentView;
- (NSRect)contentRectForFrameRect:(NSRect)r;
- (BOOL)isKeyWindow;
- (id)firstResponder;
- (NSString *)tirolAccessibilityRole;
@end

// ------------------------------------------------------------------ names

#define MAX_NAMES 128
static NSString *names[MAX_NAMES];
static int nnames;

NSString *TirolAXName(const char *utf8) {
    for (int i = 0; i < nnames; i++)
        if (strcmp([names[i] UTF8String], utf8) == 0)
            return names[i];
    if (nnames == MAX_NAMES)
        TirolAXUnsupported("ax_name_table_full");
    names[nnames] = [[NSString alloc] initWithUTF8String:utf8];
    return names[nnames++];
}

static BOOL eq(NSString *a, const char *b) { return a && strcmp([a UTF8String], b) == 0; }

void TirolAXUnsupported(const char *what) {
    const char *launch = getenv("TIROL_LAUNCH");
    fprintf(stderr, "T0 UNSUPPORTED %s %s\n", launch && *launch ? launch : "0", what);
    fflush(stderr);
    exit(77);
}

// ------------------------------------------------------------------ side table
// Fixed size; linear search. Overrides and liveness per object.

#define MAX_TRACKED 4096
typedef struct {
    id obj;
    unsigned long long gen;
    NSString *role, *title, *label, *ident;
    signed char element; // -1 unset
    NSMutableArray *chrome; // windows: title-bar elements, owned
} Entry;
static Entry table[MAX_TRACKED];
static unsigned long long nextGen = 1;

static Entry *find(id obj) {
    if (!obj) return NULL;
    for (int i = 0; i < MAX_TRACKED; i++)
        if (table[i].obj == obj) return &table[i];
    return NULL;
}

static Entry *entry(id obj) {
    Entry *e = find(obj);
    if (e) return e;
    for (int i = 0; i < MAX_TRACKED; i++)
        if (!table[i].obj) {
            e = &table[i];
            memset(e, 0, sizeof *e);
            e->obj = obj;
            e->gen = nextGen++;
            e->element = -1;
            return e;
        }
    TirolAXUnsupported("ax_table_full");
}

unsigned long long TirolAccessibilityTrack(id obj) { return obj ? entry(obj)->gen : 0; }
unsigned long long TirolAccessibilityGeneration(id obj) {
    Entry *e = find(obj);
    return e ? e->gen : 0;
}

static void setStr(NSString **slot, NSString *v) {
    [v retain];
    [*slot release];
    *slot = v;
}

void TirolAccessibilityForget(id obj) {
    Entry *e = find(obj);
    if (!e) return;
    NSMutableArray *chrome = e->chrome;
    setStr(&e->role, nil);
    setStr(&e->title, nil);
    setStr(&e->label, nil);
    setStr(&e->ident, nil);
    e->obj = nil;
    e->chrome = nil;
    if (chrome) {
        for (NSUInteger i = 0; i < [chrome count]; i++)
            TirolAccessibilityForget([chrome objectAtIndex:i]);
        [chrome release];
    }
}

static id application;
void TirolAccessibilitySetApplication(id app) { application = app; }
id TirolAccessibilityApplication(void) { return application; }

static double screenHeight = 1080;
void TirolAccessibilitySetScreenHeight(double h) { screenHeight = h; }
double TirolAccessibilityScreenHeight(void) { return screenHeight; }

// ------------------------------------------------------------------ defaults

static BOOL isA(id obj, const char *cls) {
    Class c = objc_getClass(cls);
    return c && [obj isKindOfClass:c];
}

static NSString *defaultRole(id v) {
    if ([v respondsToSelector:@selector(tirolAccessibilityRole)]) {
        NSString *r = [v tirolAccessibilityRole];
        if (r) return r;
    }
    if (isA(v, "NSButton")) return NSAccessibilityButtonRole;
    if (isA(v, "NSTextField"))
        return [v isEditable] || [v isBezeled] ? NSAccessibilityTextFieldRole : NSAccessibilityStaticTextRole;
    if (isA(v, "NSProgressIndicator")) return NSAccessibilityProgressIndicatorRole;
    if (isA(v, "NSControl")) return NSAccessibilityUnknownRole;
    return NSAccessibilityGroupRole;
}

static BOOL viewIsElement(id v) {
    Entry *e = find(v);
    if (e && e->element >= 0) return e->element;
    return isA(v, "NSControl") || isA(v, "NSProgressIndicator");
}

// Accessibility children of a view's subtree: elements stop the walk,
// non-element containers are flattened, hidden views are skipped.
static void collect(id view, NSMutableArray *out) {
    NSArray *subs = [view subviews];
    for (NSUInteger i = 0; i < [subs count]; i++) {
        id s = [subs objectAtIndex:i];
        if ([s isHidden]) continue;
        if (viewIsElement(s)) [out addObject:s];
        else collect(s, out);
    }
}

// View frame in Cocoa screen coordinates.
static NSRect viewScreenFrame(id v) {
    NSRect r = [v frame];
    id p = [v superview];
    if (!p) { // a content view fills its window's content rect
        id w = [v window];
        if (w) {
            NSRect c = [w contentRectForFrameRect:[w frame]];
            r.origin.x += c.origin.x;
            r.origin.y += c.origin.y;
        }
        return r;
    }
    if ([p isFlipped]) r.origin.y = [p frame].size.height - r.origin.y - r.size.height;
    for (id q = [p superview]; q; p = q, q = [q superview]) {
        NSRect f = [p frame];
        if ([q isFlipped]) f.origin.y = [q frame].size.height - f.origin.y - f.size.height;
        r.origin.x += f.origin.x;
        r.origin.y += f.origin.y;
    }
    id w = [p window];
    if (w) {
        NSRect c = [w contentRectForFrameRect:[w frame]];
        r.origin.x += c.origin.x + [p frame].origin.x;
        r.origin.y += c.origin.y + [p frame].origin.y;
    }
    return r;
}

// ------------------------------------------------------------------ NSView

@implementation NSView (NSAccessibility)
- (NSAccessibilityRole)accessibilityRole {
    Entry *e = find(self);
    return e && e->role ? e->role : defaultRole(self);
}
- (NSAccessibilitySubrole)accessibilitySubrole { return nil; }
- (NSString *)accessibilityTitle {
    Entry *e = find(self);
    if (e && e->title) return e->title;
    NSString *r = [self accessibilityRole];
    if ((eq(r, "AXButton") || eq(r, "AXCheckBox")) && [self respondsToSelector:@selector(title)]) {
        NSString *t = [self title];
        return t && [t length] ? t : nil;
    }
    return nil;
}
- (NSString *)accessibilityLabel { Entry *e = find(self); return e ? e->label : nil; }
- (NSString *)accessibilityIdentifier { Entry *e = find(self); return e ? e->ident : nil; }
- (id)accessibilityValue {
    NSString *r = [self accessibilityRole];
    if ((eq(r, "AXStaticText") || eq(r, "AXTextField")) && [self respondsToSelector:@selector(stringValue)])
        return [self stringValue];
    if (eq(r, "AXCheckBox") && [self respondsToSelector:@selector(state)]) {
        NSInteger s = [self state]; // NSControlStateValueMixed (-1) reads 2 over AX
        return [NSNumber numberWithDouble:s < 0 ? 2 : s > 0 ? 1 : 0];
    }
    if (eq(r, "AXProgressIndicator") && [self respondsToSelector:@selector(doubleValue)]) {
        if ([self isIndeterminate]) return nil;
        double lo = [self minValue], hi = [self maxValue], v = [self doubleValue];
        return [NSNumber numberWithDouble:hi > lo ? (v - lo) / (hi - lo) : 0];
    }
    return nil;
}
- (id)accessibilityParent {
    for (id p = [self superview]; p; p = [p superview])
        if (viewIsElement(p)) return p;
    return [self window];
}
- (NSArray *)accessibilityChildren {
    NSMutableArray *a = [[[NSMutableArray alloc] init] autorelease];
    collect(self, a);
    return a;
}
- (NSRect)accessibilityFrame { return viewScreenFrame(self); }
- (BOOL)isAccessibilityElement { return viewIsElement(self); }
- (BOOL)isAccessibilityEnabled {
    return [self respondsToSelector:@selector(isEnabled)] ? [self isEnabled] : YES;
}
- (BOOL)isAccessibilityFocused {
    id w = [self window];
    return w && [w firstResponder] == self;
}
- (BOOL)accessibilityPerformPress {
    NSString *r = [self accessibilityRole];
    if (!(eq(r, "AXButton") || eq(r, "AXCheckBox")) || ![self isAccessibilityEnabled]) return NO;
    [self performClick:nil];
    return YES;
}
- (void)setAccessibilityRole:(NSAccessibilityRole)r { setStr(&entry(self)->role, r); }
- (void)setAccessibilityLabel:(NSString *)s { setStr(&entry(self)->label, s); }
- (void)setAccessibilityTitle:(NSString *)s { setStr(&entry(self)->title, s); }
- (void)setAccessibilityIdentifier:(NSString *)s { setStr(&entry(self)->ident, s); }
- (void)setAccessibilityElement:(BOOL)yes { entry(self)->element = yes ? 1 : 0; }
@end

// ------------------------------------------------------------------ NSWindow

// Title-bar chrome. Geometry is a stand-in until the window server (X02) and
// window frame (U01) publish theirs: traffic lights at the left, title centred.
#define TITLE_GLYPH_W 7.0
static void layoutChrome(id w, NSMutableArray *chrome) {
    NSRect f = [w frame], c = [w contentRectForFrameRect:f];
    double barH = f.size.height - c.size.height, top = f.origin.y + f.size.height;
    for (int i = 0; i < 3; i++) {
        NSAccessibilityElement *b = [chrome objectAtIndex:i];
        [b setAccessibilityFrame:NSMakeRect(f.origin.x + 9 + 20 * i, top - barH / 2 - 7, 14, 14)];
    }
    NSAccessibilityElement *t = [chrome objectAtIndex:3];
    NSString *title = [w title];
    double tw = title ? TITLE_GLYPH_W * (double)[title length] : 0;
    [t setAccessibilityFrame:NSMakeRect(f.origin.x + (f.size.width - tw) / 2, top - barH / 2 - 8, tw, 16)];
    [t setAccessibilityValue:title];
}

static NSArray *chromeFor(id w) {
    Entry *e = entry(w);
    if (!e->chrome) {
        e->chrome = [[NSMutableArray alloc] init];
        const char *sub[3] = {"AXCloseButton", "AXMinimizeButton", "AXZoomButton"};
        for (int i = 0; i < 3; i++) {
            NSAccessibilityElement *b = [NSAccessibilityElement elementWithRole:NSAccessibilityButtonRole
                                                                          frame:NSMakeRect(0, 0, 0, 0) parent:w];
            [b setAccessibilitySubrole:TirolAXName(sub[i])];
            [e->chrome addObject:b];
        }
        [e->chrome addObject:[NSAccessibilityElement elementWithRole:NSAccessibilityStaticTextRole
                                                               frame:NSMakeRect(0, 0, 0, 0) parent:w]];
    }
    layoutChrome(w, e->chrome);
    return e->chrome;
}

@implementation NSWindow (NSAccessibility)
- (NSAccessibilityRole)accessibilityRole {
    Entry *e = find(self);
    return e && e->role ? e->role : NSAccessibilityWindowRole;
}
- (NSAccessibilitySubrole)accessibilitySubrole { return NSAccessibilityStandardWindowSubrole; }
- (NSString *)accessibilityTitle {
    Entry *e = find(self);
    return e && e->title ? e->title : [self title];
}
- (NSString *)accessibilityLabel { Entry *e = find(self); return e ? e->label : nil; }
- (NSString *)accessibilityIdentifier { Entry *e = find(self); return e ? e->ident : nil; }
- (id)accessibilityValue { return nil; }
- (id)accessibilityParent { return application; }
- (NSArray *)accessibilityChildren {
    NSMutableArray *a = [[[NSMutableArray alloc] init] autorelease];
    id cv = [self contentView];
    if (cv && ![cv isHidden]) {
        if (viewIsElement(cv)) [a addObject:cv];
        else collect(cv, a);
    }
    NSArray *chrome = chromeFor(self);
    for (NSUInteger i = 0; i < [chrome count]; i++)
        [a addObject:[chrome objectAtIndex:i]];
    return a;
}
- (NSRect)accessibilityFrame { return [self frame]; }
- (BOOL)isAccessibilityElement { Entry *e = find(self); return !e || e->element != 0; }
- (BOOL)isAccessibilityEnabled { return YES; }
- (BOOL)isAccessibilityFocused { return [self isKeyWindow]; }
- (BOOL)accessibilityPerformPress { return NO; }
- (void)setAccessibilityRole:(NSAccessibilityRole)r { setStr(&entry(self)->role, r); }
- (void)setAccessibilityLabel:(NSString *)s { setStr(&entry(self)->label, s); }
- (void)setAccessibilityTitle:(NSString *)s { setStr(&entry(self)->title, s); }
- (void)setAccessibilityIdentifier:(NSString *)s { setStr(&entry(self)->ident, s); }
- (void)setAccessibilityElement:(BOOL)yes { entry(self)->element = yes ? 1 : 0; }
@end

// ------------------------------------------------------------------ elements

@implementation NSAccessibilityElement
+ (id)elementWithRole:(NSAccessibilityRole)r frame:(NSRect)f parent:(id)p {
    NSAccessibilityElement *e = [[self alloc] init];
    e->role = [r retain];
    e->frame = f;
    e->parent = p;
    e->enabled = YES;
    return [e autorelease];
}
- (void)dealloc {
    TirolAccessibilityForget(self);
    [role release]; [subrole release]; [title release]; [label release]; [ident release]; [value release];
    [super dealloc];
}
- (NSAccessibilityRole)accessibilityRole { return role; }
- (NSAccessibilitySubrole)accessibilitySubrole { return subrole; }
- (NSString *)accessibilityTitle { return title; }
- (NSString *)accessibilityLabel { return label; }
- (NSString *)accessibilityIdentifier { return ident; }
- (id)accessibilityValue { return value; }
- (id)accessibilityParent { return parent; }
- (NSArray *)accessibilityChildren { return [NSArray array]; }
- (NSRect)accessibilityFrame { return frame; }
- (BOOL)isAccessibilityElement { return YES; }
- (BOOL)isAccessibilityEnabled { return enabled; }
- (BOOL)isAccessibilityFocused { return NO; }
- (BOOL)accessibilityPerformPress { return NO; }
- (void)setAccessibilityRole:(NSAccessibilityRole)r { setStr(&role, r); }
- (void)setAccessibilitySubrole:(NSAccessibilitySubrole)s { setStr(&subrole, s); }
- (void)setAccessibilityLabel:(NSString *)s { setStr(&label, s); }
- (void)setAccessibilityTitle:(NSString *)s { setStr(&title, s); }
- (void)setAccessibilityIdentifier:(NSString *)s { setStr(&ident, s); }
- (void)setAccessibilityValue:(id)v { setStr(&value, v); }
- (void)setAccessibilityFrame:(NSRect)f { frame = f; }
- (void)setAccessibilityElement:(BOOL)yes { (void)yes; }
@end
