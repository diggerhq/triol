// STUB (test configuration only). See AppKit.h.
#import <AppKit/AppKit.h>
#import "../../NSAccessibility.h"

typedef void (*ActionIMP)(id, SEL, id);
extern ActionIMP class_getMethodImplementation(Class, SEL);

@implementation NSView
- (id)initWithFrame:(NSRect)f {
    frame_ = f;
    subviews_ = [[NSMutableArray alloc] init];
    return self;
}
- (void)dealloc {
    TirolAccessibilityForget(self);
    for (NSUInteger i = 0; i < [subviews_ count]; i++)
        ((NSView *)[subviews_ objectAtIndex:i])->superview_ = nil;
    [subviews_ release];
    [super dealloc];
}
- (NSRect)frame { return frame_; }
- (void)setFrame:(NSRect)f { frame_ = f; }
- (BOOL)isFlipped { return NO; }
- (BOOL)isHidden { return hidden_; }
- (void)setHidden:(BOOL)h { hidden_ = h; }
- (NSArray *)subviews { return subviews_; }
- (NSView *)superview { return superview_; }
- (NSWindow *)window { return window_; }
static void setWindow(NSView *v, NSWindow *w) {
    v->window_ = w;
    for (NSUInteger i = 0; i < [v->subviews_ count]; i++)
        setWindow([v->subviews_ objectAtIndex:i], w);
}
- (void)addSubview:(NSView *)v {
    [subviews_ addObject:v];
    v->superview_ = self;
    setWindow(v, window_);
}
- (void)removeFromSuperview {
    NSView *p = superview_;
    if (!p) return;
    superview_ = nil;
    setWindow(self, nil);
    [p->subviews_ removeObjectIdenticalTo:self]; // may dealloc self
}
@end

@implementation NSFlippedView
- (BOOL)isFlipped { return YES; }
@end

@implementation NSControl
- (id)initWithFrame:(NSRect)f {
    self = [super initWithFrame:f];
    enabled_ = YES;
    stringValue_ = [[NSString alloc] initWithUTF8String:""];
    return self;
}
- (void)dealloc { [stringValue_ release]; [super dealloc]; }
- (BOOL)isEnabled { return enabled_; }
- (void)setEnabled:(BOOL)e { enabled_ = e; }
- (NSString *)stringValue { return stringValue_; }
- (void)setStringValue:(NSString *)s { [s retain]; [stringValue_ release]; stringValue_ = s; }
- (double)doubleValue { return doubleValue_; }
- (void)setDoubleValue:(double)d { doubleValue_ = d; }
- (void)setTarget:(id)t { target_ = t; }
- (void)setAction:(SEL)a { action_ = a; }
- (void)performClick:(id)sender {
    (void)sender;
    if (target_ && action_) class_getMethodImplementation([target_ class], action_)(target_, action_, self);
}
@end

@implementation NSTextField
+ (id)labelWithString:(NSString *)s {
    NSTextField *t = [[self alloc] initWithFrame:NSMakeRect(0, 0, 0, 0)];
    [t setStringValue:s];
    t->editable_ = t->bezeled_ = NO;
    return [t autorelease];
}
- (id)initWithFrame:(NSRect)f { // an editable, bezeled field, as on the Mac
    self = [super initWithFrame:f];
    editable_ = bezeled_ = YES;
    return self;
}
- (BOOL)isEditable { return editable_; }
- (BOOL)isBezeled { return bezeled_; }
@end

@implementation NSButton
+ (id)buttonWithTitle:(NSString *)t target:(id)target action:(SEL)a {
    NSButton *b = [[self alloc] initWithFrame:NSMakeRect(0, 0, 0, 0)];
    b->title_ = [t retain];
    [b setTarget:target];
    [b setAction:a];
    return [b autorelease];
}
+ (id)checkboxWithTitle:(NSString *)t target:(id)target action:(SEL)a {
    NSButton *b = [self buttonWithTitle:t target:target action:a];
    b->isSwitch_ = YES;
    return b;
}
- (void)dealloc { [title_ release]; [super dealloc]; }
- (NSString *)title { return title_; }
- (NSInteger)state { return state_; }
- (void)setState:(NSInteger)s { state_ = s; }
- (NSString *)tirolAccessibilityRole { return isSwitch_ ? NSAccessibilityCheckBoxRole : nil; }
- (void)performClick:(id)sender {
    if (!enabled_) return;
    if (isSwitch_) state_ = state_ ? 0 : 1;
    [super performClick:sender];
}
@end

@implementation NSProgressIndicator
- (id)initWithFrame:(NSRect)f {
    self = [super initWithFrame:f];
    max_ = 100;
    indeterminate_ = YES;
    return self;
}
- (double)doubleValue { return value_; }
- (void)setDoubleValue:(double)v { value_ = v; }
- (double)minValue { return min_; }
- (double)maxValue { return max_; }
- (void)setMinValue:(double)v { min_ = v; }
- (void)setMaxValue:(double)v { max_ = v; }
- (BOOL)isIndeterminate { return indeterminate_; }
- (void)setIndeterminate:(BOOL)b { indeterminate_ = b; }
@end

#define TITLEBAR 32.0
@implementation NSWindow
- (id)initWithContentRect:(NSRect)r {
    frame_ = NSMakeRect(r.origin.x, r.origin.y, r.size.width, r.size.height + TITLEBAR);
    return self;
}
- (void)dealloc {
    TirolAccessibilityForget(self);
    [contentView_ release];
    [title_ release];
    [super dealloc];
}
- (NSRect)frame { return frame_; }
- (NSRect)contentRectForFrameRect:(NSRect)f {
    return NSMakeRect(f.origin.x, f.origin.y, f.size.width, f.size.height - TITLEBAR);
}
- (NSView *)contentView { return contentView_; }
- (void)setContentView:(NSView *)v {
    [v retain];
    [contentView_ release];
    contentView_ = v;
    setWindow(v, self);
}
- (NSString *)title { return title_; }
- (void)setTitle:(NSString *)t { [t retain]; [title_ release]; title_ = t; }
- (BOOL)isKeyWindow { return key_; }
- (void)makeKeyWindow { key_ = YES; }
- (id)firstResponder { return firstResponder_ ? firstResponder_ : self; }
- (BOOL)makeFirstResponder:(id)r { firstResponder_ = r; return YES; }
@end

@implementation NSApplication
- (id)init { windows_ = [[NSMutableArray alloc] init]; return self; }
- (void)dealloc { [windows_ release]; [super dealloc]; }
- (NSArray *)windows { return windows_; }
- (void)addWindow:(NSWindow *)w { [windows_ addObject:w]; }
@end
