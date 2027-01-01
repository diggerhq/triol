// U03 · NSControl/NSCell and the first control set. Original code written for
// Tirol from public AppKit interface facts; no third-party source or artwork.
#import "Controls.h"

// Objective-C runtime entry points with the same names in Apple objc4 and GNU libobjc.
typedef void (*U03Imp)(id, SEL, id);
extern BOOL class_respondsToSelector(Class, SEL);
extern U03Imp class_getMethodImplementation(Class, SEL);
extern Class class_getSuperclass(Class);

@protocol U03Image
- (NSSize)size;
@end

// Private hooks shared between controls and their cells.
@interface NSCell ()
- (void)u03CommitAt:(NSPoint)p;
@end
@interface NSPopUpButtonCell ()
- (NSInteger)u03ItemAt:(NSPoint)p inView:(NSView *)v;
@end
@interface NSSegmentedCell ()
- (NSInteger)u03Momentary;
@end
#define CELL(T) ((T *)cell)

// Regular-size metrics in points. Hypotheses pending a Mac capture (C01);
// metrics.tsv is the machine-readable copy and check.sh keeps them equal.
static const struct { const char *name; double value; } metrics[] = {
    {"push_height", 21}, {"push_pad", 14}, {"push_min_width", 32},
    {"check_height", 16}, {"check_box", 14}, {"check_gap", 6},
    {"label_height", 16}, {"label_pad", 2}, {"field_height", 21}, {"field_pad", 2},
    {"slider_height", 21}, {"slider_knob", 21}, {"slider_track", 4},
    {"popup_height", 20}, {"popup_pad", 10}, {"popup_arrows", 22}, {"menu_item", 22},
    {"segment_height", 22}, {"segment_pad", 10},
    {"stepper_width", 15}, {"stepper_height", 22},
    {"bar_height", 20}, {"spinner_size", 32},
    {"box_title", 16}, {"box_margin", 5},
};
double U03Metric(const char *name) {
    for (unsigned i = 0; i < sizeof metrics / sizeof *metrics; i++) {
        const char *a = metrics[i].name, *b = name;
        while (*a && *a == *b) a++, b++;
        if (*a == *b) return metrics[i].value;
    }
    U01Unsupported("u03_metric");
}
#define M(n) U03Metric(#n)

static BOOL inside(NSRect r, NSPoint p) {
    return p.x >= r.origin.x && p.y >= r.origin.y &&
           p.x < r.origin.x + r.size.width && p.y < r.origin.y + r.size.height;
}
static NSRect rect(double x, double y, double w, double h) { return (NSRect){{x, y}, {w, h}}; }
static double clamp(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }
static void assign(NSString **slot, NSString *s) {
    [s retain];
    [*slot release];
    *slot = s;
}
static BOOL U03IsKind(id obj, Class c) {
    for (Class k = obj ? [(id)obj class] : (Class)0; k; k = class_getSuperclass(k))
        if (k == c) return YES;
    return NO;
}

// Sends `a` to `t`, or to the first responder chain member that implements it.
static BOOL U03SendAction(SEL a, id t, id sender) {
    if (!a) return NO;
    if (!t) {
        NSWindow *w = [(NSView *)sender window];
        NSResponder *r = [w firstResponder];
        for (r = r ? r : (NSResponder *)w; r; r = [r nextResponder])
            if (class_respondsToSelector([(id)r class], a)) break;
        t = r;
        if (!t) return NO;
    } else if (!class_respondsToSelector([(id)t class], a)) {
        U01Unsupported("u03_unrecognized_action");
    }
    class_getMethodImplementation([(id)t class], a)(t, a, sender);
    return YES;
}

@implementation NSCell
+ (BOOL)prefersTrackingUntilMouseUp { return NO; }
- (id)init { return [self initTextCell:nil]; }
- (id)initTextCell:(NSString *)s {
    if ((self = [super init])) {
        assign(&title, s);
        sendMask = NSEventMaskLeftMouseUp;
    }
    return self;
}
- (id)initImageCell:(id)img {
    if ((self = [self initTextCell:nil])) image = [img retain];
    return self;
}
- (void)dealloc {
    [title release];
    [image release];
    [super dealloc];
}
- (NSString *)title { return title; }
- (void)setTitle:(NSString *)s { assign(&title, s); [view setNeedsDisplay:YES]; }
- (NSString *)stringValue { return title; }
- (void)setStringValue:(NSString *)s { [self setTitle:s]; }
- (double)doubleValue { return value; }
- (void)setDoubleValue:(double)v { value = v; [view setNeedsDisplay:YES]; }
- (NSInteger)integerValue { return (NSInteger)value; }
- (NSInteger)state { return state; }
- (void)setState:(NSInteger)s {
    if (s == NSControlStateValueMixed && !mixed) s = NSControlStateValueOn;
    state = s < 0 ? -1 : s > 0;
    [view setNeedsDisplay:YES];
}
// Three-state order from the public docs: on, off, mixed, on.
- (NSInteger)nextState {
    if (state == NSControlStateValueOn) return NSControlStateValueOff;
    if (state == NSControlStateValueOff && mixed) return NSControlStateValueMixed;
    return NSControlStateValueOn;
}
- (void)setNextState { [self setState:[self nextState]]; }
- (BOOL)allowsMixedState { return mixed; }
- (void)setAllowsMixedState:(BOOL)f { mixed = f; }
- (BOOL)isEnabled { return !disabled; }
- (void)setEnabled:(BOOL)f { disabled = !f; [view setNeedsDisplay:YES]; }
- (BOOL)isHighlighted { return highlighted; }
- (void)setHighlighted:(BOOL)f {
    if (highlighted != f) [view setNeedsDisplay:YES];
    highlighted = f;
}
- (BOOL)isEditable { return editable; }
- (void)setEditable:(BOOL)f { editable = f; }
- (BOOL)isContinuous { return continuous; }
- (void)setContinuous:(BOOL)f { continuous = f; }
- (BOOL)isBordered { return bordered; }
- (void)setBordered:(BOOL)f { bordered = f; }
- (BOOL)isBezeled { return bezeled; }
- (void)setBezeled:(BOOL)f { bezeled = f; }
- (NSInteger)tag { return tag; }
- (void)setTag:(NSInteger)t { tag = t; }
- (id)image { return image; }
- (void)setImage:(id)img { [img retain]; [image release]; image = img; [view setNeedsDisplay:YES]; }
// A plain NSCell has no target or action; AppKit raises here. Tirol traps.
- (id)target { return nil; }
- (void)setTarget:(id)t { (void)t; U01Unsupported("u03_cell_target"); }
- (SEL)action { return 0; }
- (void)setAction:(SEL)a { (void)a; U01Unsupported("u03_cell_action"); }
- (NSUInteger)sendActionOn:(NSUInteger)mask {
    NSUInteger old = sendMask;
    sendMask = mask;
    return old;
}
- (NSView *)controlView { return view; }
- (void)setControlView:(NSView *)v { view = v; } // borrowed: the control owns the cell
- (NSSize)cellSize {
    double w = title ? U03TextWidth(title) : 0;
    return (NSSize){w + 2 * M(label_pad), M(label_height)};
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    if (image) U03Draw(U03Image, r, U03Ink, nil);
    if (title) U03Draw(U03Text, r, disabled ? U03Dim : U03Ink, title);
}
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v { (void)p; (void)v; return YES; }
- (BOOL)continueTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v {
    (void)last; (void)p; (void)v;
    return YES;
}
- (void)stopTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v mouseIsUp:(BOOL)up {
    (void)last; (void)p; (void)v; (void)up;
}
// Called once for a mouse-up that ends tracking inside the cell.
- (void)u03CommitAt:(NSPoint)p { (void)p; }
- (BOOL)u03Sends:(NSUInteger)mask { return (sendMask & mask) != 0; }
- (BOOL)trackMouse:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v untilMouseUp:(BOOL)untilUp {
    NSPoint p = [v convertPoint:[e locationInWindow] fromView:nil], last = p;
    if (![self startTrackingAt:p inView:v]) return NO;
    if ([e type] == NSEventTypeLeftMouseDown && [self u03Sends:NSEventMaskLeftMouseDown])
        [(NSControl *)v sendAction:[self action] to:[self target]];
    for (;;) {
        NSEvent *n = U03NextEvent();
        if (!n) U01Unsupported("u03_tracking_eof");
        p = [v convertPoint:[n locationInWindow] fromView:nil];
        BOOL in = inside(r, p);
        if ([n type] == NSEventTypeLeftMouseDragged) {
            if (!in && !untilUp) {
                [self stopTracking:last at:p inView:v mouseIsUp:NO];
                return NO;
            }
            [self continueTracking:last at:p inView:v];
            if (continuous)
                [(NSControl *)v sendAction:[self action] to:[self target]];
            last = p;
        } else if ([n type] == NSEventTypeLeftMouseUp) {
            [self stopTracking:last at:p inView:v mouseIsUp:YES];
            if (in || untilUp) {
                [self u03CommitAt:p];
                if ([self u03Sends:NSEventMaskLeftMouseUp])
                    [(NSControl *)v sendAction:[self action] to:[self target]];
            }
            return YES;
        } else {
            U01Unsupported("u03_tracking_event");
        }
    }
}
@end

@implementation NSActionCell
- (id)target { return target; } // borrowed, as in AppKit
- (void)setTarget:(id)t { target = t; }
- (SEL)action { return action; }
- (void)setAction:(SEL)a { action = a; }
@end

@implementation NSButtonCell
- (id)initTextCell:(NSString *)s {
    if ((self = [super initTextCell:s])) {
        bordered = YES;
        bezelStyle = NSBezelStyleRounded;
    }
    return self;
}
- (NSButtonType)u03ButtonType { return type; }
- (void)setButtonType:(NSButtonType)t {
    if ((unsigned)t > NSButtonTypeMomentaryPushIn) U01Unsupported("u03_button_type");
    type = t;
}
- (NSUInteger)bezelStyle { return bezelStyle; }
- (void)setBezelStyle:(NSUInteger)s {
    if (s != NSBezelStyleRounded && s != NSBezelStyleRegularSquare) U01Unsupported("u03_bezel_style");
    bezelStyle = s;
}
static BOOL keepsState(NSButtonType t) {
    return t == NSButtonTypePushOnPushOff || t == NSButtonTypeToggle || t == NSButtonTypeSwitch ||
           t == NSButtonTypeRadio || t == NSButtonTypeOnOff;
}
static BOOL isMark(NSButtonType t) { return t == NSButtonTypeSwitch || t == NSButtonTypeRadio; }
- (void)u03CommitAt:(NSPoint)p {
    (void)p;
    if (type == NSButtonTypeRadio) [self setState:NSControlStateValueOn];
    else if (keepsState(type)) [self setNextState];
}
- (NSSize)cellSize {
    double w = title ? U03TextWidth(title) : 0;
    if (isMark(type)) return (NSSize){M(check_box) + (title ? M(check_gap) + w : 0), M(check_height)};
    w += 2 * M(push_pad);
    return (NSSize){w < M(push_min_width) ? M(push_min_width) : w, M(push_height)};
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    U03Role ink = disabled ? U03Dim : U03Ink;
    if (isMark(type)) {
        double b = M(check_box);
        NSRect box = rect(0, r.origin.y + (r.size.height - b) / 2, b, b);
        U03Draw(U03Bezel, box, highlighted ? U03Pressed : state ? U03Accent : U03Face, nil);
        if (state) U03Draw(state < 0 ? U03Dash : type == NSButtonTypeRadio ? U03Dot : U03Check, box, U03Face, nil);
        if (title) U03Draw(U03Text, rect(b + M(check_gap), r.origin.y, r.size.width - b - M(check_gap), r.size.height), ink, title);
        return;
    }
    BOOL lit = highlighted || (keepsState(type) && state == NSControlStateValueOn);
    if (bordered) U03Draw(U03Bezel, r, highlighted ? U03Pressed : lit ? U03Accent : U03Face, nil);
    if (image) U03Draw(U03Image, r, ink, nil);
    if (title) U03Draw(U03Text, r, ink, title);
}
@end

@implementation NSTextFieldCell
- (NSSize)cellSize {
    if (!bezeled) return [super cellSize];
    double w = title ? U03TextWidth(title) : 0;
    return (NSSize){w + 2 * M(field_pad) + 2, M(field_height)};
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    if (bezeled) {
        U03Draw(U03Fill, r, U03Field, nil);
        U03Draw(U03Stroke, r, highlighted ? U03Accent : U03Track, nil);
    }
    [super drawWithFrame:r inView:v];
}
@end

@implementation NSSliderCell
+ (BOOL)prefersTrackingUntilMouseUp { return YES; }
- (id)initTextCell:(NSString *)s {
    if ((self = [super initTextCell:s])) {
        maxValue = 1;
        continuous = YES;
    }
    return self;
}
- (double)minValue { return minValue; }
- (void)setMinValue:(double)v { minValue = v; value = clamp(value, minValue, maxValue); }
- (double)maxValue { return maxValue; }
- (void)setMaxValue:(double)v { maxValue = v; value = clamp(value, minValue, maxValue); }
- (void)setDoubleValue:(double)v { [super setDoubleValue:clamp(v, minValue, maxValue)]; }
- (NSSize)cellSize { return (NSSize){2 * M(slider_knob), M(slider_height)}; }
- (void)u03Seek:(NSPoint)p {
    double k = M(slider_knob), w = [view bounds].size.width - k;
    double f = w > 0 ? clamp((p.x - k / 2) / w, 0, 1) : 0;
    [self setDoubleValue:minValue + f * (maxValue - minValue)];
}
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v {
    double old = value;
    [self u03Seek:p];
    // A continuous slider reports the jump to the clicked point at once.
    if (continuous && value != old) [(NSControl *)v sendAction:action to:target];
    return YES;
}
- (BOOL)continueTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v {
    (void)last; (void)v;
    [self u03Seek:p];
    return YES;
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    double k = M(slider_knob), t = M(slider_track), span = maxValue - minValue;
    double f = span > 0 ? (value - minValue) / span : 0, x = f * (r.size.width - k);
    double y = r.origin.y + (r.size.height - t) / 2;
    U03Draw(U03Fill, rect(k / 2, y, r.size.width - k, t), U03Track, nil);
    U03Draw(U03Fill, rect(k / 2, y, x, t), disabled ? U03Dim : U03Accent, nil);
    U03Draw(U03Knob, rect(x, r.origin.y + (r.size.height - k) / 2, k, k), highlighted ? U03Pressed : U03Face, nil);
}
@end

@implementation NSPopUpButtonCell
- (void)dealloc {
    for (unsigned i = 0; i < itemCount; i++) [items[i] release];
    [super dealloc];
}
- (void)addItemWithTitle:(NSString *)s {
    if (itemCount == 32) U01Unsupported("u03_popup_items");
    items[itemCount++] = [s retain];
    if (itemCount == 1) [self selectItemAtIndex:0];
}
- (NSInteger)numberOfItems { return itemCount; }
- (NSInteger)indexOfSelectedItem { return itemCount ? selected : -1; }
- (void)selectItemAtIndex:(NSInteger)i {
    if (i < 0 || i >= (NSInteger)itemCount) U01Unsupported("u03_popup_index");
    selected = i;
    [self setTitle:items[i]];
}
- (NSString *)titleOfSelectedItem { return itemCount ? items[selected] : nil; }
- (NSSize)cellSize {
    double w = 0;
    for (unsigned i = 0; i < itemCount; i++) {
        double x = U03TextWidth(items[i]);
        if (x > w) w = x;
    }
    return (NSSize){w + M(popup_pad) + M(popup_arrows), M(popup_height)};
}
// Items stack downward from the selected one, which covers the button.
- (NSRect)u03ItemRect:(NSInteger)i inView:(NSView *)v {
    NSRect b = [v bounds];
    double h = M(menu_item);
    return rect(0, (b.size.height - h) / 2 + (selected - i) * h, b.size.width, h);
}
- (NSInteger)u03ItemAt:(NSPoint)p inView:(NSView *)v {
    for (unsigned i = 0; i < itemCount; i++)
        if (inside([self u03ItemRect:i inView:v], p)) return i;
    return -1;
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    U03Role ink = disabled ? U03Dim : U03Ink;
    U03Draw(U03Bezel, r, highlighted ? U03Pressed : U03Face, nil);
    U03Draw(U03Text, rect(M(popup_pad) / 2, r.origin.y, r.size.width - M(popup_arrows), r.size.height), ink, title);
    U03Draw(U03Arrows, rect(r.size.width - M(popup_arrows), r.origin.y, M(popup_arrows), r.size.height), ink, nil);
}
@end

@implementation NSSegmentedCell
- (void)dealloc {
    for (unsigned i = 0; i < segments; i++) [labels[i] release];
    [super dealloc];
}
- (id)initTextCell:(NSString *)s {
    if ((self = [super initTextCell:s])) pressed = lastSelected = -1;
    return self;
}
- (void)setSegmentCount:(NSInteger)n {
    if (n < 0 || n > 16) U01Unsupported("u03_segment_count");
    for (NSUInteger i = n; i < segments; i++) { [labels[i] release]; labels[i] = nil; chosen[i] = NO; widths[i] = 0; }
    segments = n;
}
- (NSInteger)segmentCount { return segments; }
- (void)u03Check:(NSInteger)i { if (i < 0 || i >= (NSInteger)segments) U01Unsupported("u03_segment_index"); }
- (void)setLabel:(NSString *)s forSegment:(NSInteger)i { [self u03Check:i]; assign(&labels[i], s); }
- (void)setWidth:(double)w forSegment:(NSInteger)i { [self u03Check:i]; widths[i] = w; }
- (double)widthForSegment:(NSInteger)i { [self u03Check:i]; return widths[i]; }
- (double)u03Width:(NSInteger)i {
    if (widths[i] > 0) return widths[i];
    return (labels[i] ? U03TextWidth(labels[i]) : 0) + 2 * M(segment_pad);
}
- (void)setTrackingMode:(NSUInteger)m {
    if (m > NSSegmentSwitchTrackingMomentary) U01Unsupported("u03_segment_tracking");
    tracking = m;
}
- (void)setSelected:(BOOL)f forSegment:(NSInteger)i {
    [self u03Check:i];
    if (f && tracking == NSSegmentSwitchTrackingSelectOne)
        for (unsigned k = 0; k < segments; k++) chosen[k] = NO;
    chosen[i] = f;
    if (f) lastSelected = i;
    [view setNeedsDisplay:YES];
}
- (BOOL)isSelectedForSegment:(NSInteger)i { [self u03Check:i]; return chosen[i]; }
- (NSInteger)selectedSegment {
    if (tracking == NSSegmentSwitchTrackingSelectOne)
        for (unsigned k = 0; k < segments; k++) if (chosen[k]) return k;
    return tracking == NSSegmentSwitchTrackingSelectAny ? lastSelected : -1;
}
- (void)setSelectedSegment:(NSInteger)i { [self setSelected:YES forSegment:i]; }
- (NSSize)cellSize {
    double w = 0;
    for (unsigned i = 0; i < segments; i++) w += [self u03Width:i];
    return (NSSize){w, M(segment_height)};
}
- (NSInteger)u03SegmentAt:(NSPoint)p {
    double x = 0;
    for (unsigned i = 0; i < segments; i++) {
        double w = [self u03Width:i];
        if (p.x >= x && p.x < x + w) return i;
        x += w;
    }
    return -1;
}
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v {
    (void)v;
    pressed = [self u03SegmentAt:p];
    [view setNeedsDisplay:YES];
    return pressed >= 0;
}
- (BOOL)continueTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v {
    (void)last; (void)v;
    pressed = [self u03SegmentAt:p];
    return YES;
}
- (void)stopTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v mouseIsUp:(BOOL)up {
    (void)last; (void)p; (void)v; (void)up;
    [view setNeedsDisplay:YES];
}
- (void)u03CommitAt:(NSPoint)p {
    NSInteger i = [self u03SegmentAt:p];
    pressed = -1;
    if (i < 0) return;
    if (tracking == NSSegmentSwitchTrackingSelectAny) [self setSelected:!chosen[i] forSegment:i];
    else if (tracking == NSSegmentSwitchTrackingSelectOne) [self setSelected:YES forSegment:i];
    else lastSelected = i; // momentary: remembered for -selectedSegment only while sending
}
- (NSInteger)u03Momentary { return tracking == NSSegmentSwitchTrackingMomentary ? lastSelected : -1; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    double x = 0;
    for (unsigned i = 0; i < segments; i++) {
        double w = [self u03Width:i];
        NSRect s = rect(x, r.origin.y, w, r.size.height);
        U03Draw(U03Bezel, s, (NSInteger)i == pressed ? U03Pressed : chosen[i] ? U03Accent : U03Face, nil);
        if (labels[i]) U03Draw(U03Text, s, disabled ? U03Dim : U03Ink, labels[i]);
        x += w;
    }
}
@end

@implementation NSStepperCell
- (id)initTextCell:(NSString *)s {
    if ((self = [super initTextCell:s])) {
        maxValue = 59;
        increment = 1;
        wraps = autorepeat = YES;
        sendMask = NSEventMaskLeftMouseDown | NSEventMaskPeriodic;
        pressedPart = 0;
    }
    return self;
}
- (void)setMinValue:(double)v { minValue = v; }
- (void)setMaxValue:(double)v { maxValue = v; }
- (double)maxValue { return maxValue; }
- (void)setIncrement:(double)v { increment = v; }
- (void)setValueWraps:(BOOL)f { wraps = f; }
- (BOOL)valueWraps { return wraps; }
- (NSSize)cellSize { return (NSSize){M(stepper_width), M(stepper_height)}; }
// The step happens on mouse-down; the action follows from sendMask.
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v {
    pressedPart = p.y >= [v bounds].size.height / 2 ? 1 : -1;
    double n = value + pressedPart * increment;
    if (n > maxValue) n = wraps ? minValue : maxValue;
    if (n < minValue) n = wraps ? maxValue : minValue;
    [self setDoubleValue:n];
    return YES;
}
- (void)stopTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v mouseIsUp:(BOOL)up {
    (void)last; (void)p; (void)v; (void)up;
    pressedPart = 0;
    [view setNeedsDisplay:YES];
}
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    double h = r.size.height / 2;
    U03Draw(U03Bezel, rect(0, h, r.size.width, h), pressedPart > 0 ? U03Pressed : U03Face, nil);
    U03Draw(U03Bezel, rect(0, 0, r.size.width, h), pressedPart < 0 ? U03Pressed : U03Face, nil);
    U03Draw(U03Arrows, r, disabled ? U03Dim : U03Ink, nil);
}
@end

@implementation NSImageCell
- (NSSize)cellSize { return image ? [(id<U03Image>)image size] : (NSSize){0, 0}; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v {
    (void)v;
    if (!image) return;
    NSSize s = [(id<U03Image>)image size];
    U03Draw(U03Image, rect((r.size.width - s.width) / 2, (r.size.height - s.height) / 2, s.width, s.height), U03Ink, nil);
}
@end

@implementation NSControl
+ (Class)cellClass { return [NSActionCell class]; }
- (id)initWithFrame:(NSRect)r {
    if ((self = [super initWithFrame:r])) {
        NSCell *c = [[[[(id)self class] cellClass] alloc] init];
        [self setCell:c];
        [c release];
    }
    return self;
}
- (void)dealloc {
    [cell setControlView:nil];
    [cell release];
    [super dealloc];
}
- (id)cell { return cell; }
- (void)setCell:(NSCell *)c {
    [c retain];
    [cell setControlView:nil];
    [cell release];
    cell = c;
    [cell setControlView:self];
    [self setNeedsDisplay:YES];
}
- (id)target { return [cell target]; }
- (void)setTarget:(id)t { [cell setTarget:t]; }
- (SEL)action { return [cell action]; }
- (void)setAction:(SEL)a { [cell setAction:a]; }
- (BOOL)sendAction:(SEL)a to:(id)t { return U03SendAction(a, t, self); }
- (NSUInteger)sendActionOn:(NSUInteger)mask { return [cell sendActionOn:mask]; }
- (BOOL)isEnabled { return [cell isEnabled]; }
- (void)setEnabled:(BOOL)f { [cell setEnabled:f]; }
- (BOOL)isContinuous { return [cell isContinuous]; }
- (void)setContinuous:(BOOL)f { [cell setContinuous:f]; }
- (NSInteger)tag { return [cell tag]; }
- (void)setTag:(NSInteger)t { [cell setTag:t]; }
- (NSString *)stringValue { return [cell stringValue]; }
- (void)setStringValue:(NSString *)s { [cell setStringValue:s]; }
- (double)doubleValue { return [cell doubleValue]; }
- (void)setDoubleValue:(double)v { [cell setDoubleValue:v]; }
- (NSInteger)integerValue { return [cell integerValue]; }
- (NSSize)intrinsicContentSize { return [cell cellSize]; }
- (void)sizeToFit { [self setFrameSize:[cell cellSize]]; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    [cell drawWithFrame:[self bounds] inView:self];
}
// AppKit shape: track while the button is down; re-enter tracking when the
// pointer comes back inside, and stop at mouse-up wherever it happens.
- (void)mouseDown:(NSEvent *)e {
    if (![cell isEnabled]) return;
    BOOL until = [[(id)cell class] prefersTrackingUntilMouseUp];
    for (;;) {
        [cell setHighlighted:YES];
        BOOL done = [cell trackMouse:e inRect:[self bounds] ofView:self untilMouseUp:until];
        [cell setHighlighted:NO];
        if (done) return;
        for (;;) {
            e = U03NextEvent();
            if (!e) U01Unsupported("u03_tracking_eof");
            if ([e type] == NSEventTypeLeftMouseUp) return;
            if ([e type] != NSEventTypeLeftMouseDragged) U01Unsupported("u03_tracking_event");
            if (inside([self bounds], [self convertPoint:[e locationInWindow] fromView:nil])) break;
        }
    }
}
@end

@implementation NSButton
+ (Class)cellClass { return [NSButtonCell class]; }
static id button(NSString *t, id target, SEL a, NSButtonType type) {
    NSButton *b = [[NSButton alloc] initWithFrame:rect(0, 0, 0, 0)];
    [b setButtonType:type];
    [b setTitle:t];
    [b setTarget:target];
    [b setAction:a];
    [b sizeToFit];
    return b;
}
+ (id)buttonWithTitle:(NSString *)t target:(id)target action:(SEL)a {
    return button(t, target, a, NSButtonTypeMomentaryPushIn);
}
+ (id)checkboxWithTitle:(NSString *)t target:(id)target action:(SEL)a {
    return button(t, target, a, NSButtonTypeSwitch);
}
+ (id)radioButtonWithTitle:(NSString *)t target:(id)target action:(SEL)a {
    return button(t, target, a, NSButtonTypeRadio);
}
- (void)setButtonType:(NSButtonType)t {
    [CELL(NSButtonCell) setButtonType:t];
    [CELL(NSButtonCell) setBordered:!isMark(t)];
}
- (NSString *)title { return [CELL(NSButtonCell) title]; }
- (void)setTitle:(NSString *)s { [CELL(NSButtonCell) setTitle:s]; }
- (NSInteger)state { return [CELL(NSButtonCell) state]; }
- (void)setState:(NSInteger)s { [CELL(NSButtonCell) setState:s]; }
- (void)setAllowsMixedState:(BOOL)f { [CELL(NSButtonCell) setAllowsMixedState:f]; }
- (void)setBezelStyle:(NSUInteger)s { [CELL(NSButtonCell) setBezelStyle:s]; }
// Radio buttons with the same superview and action form one group.
- (BOOL)sendAction:(SEL)a to:(id)t {
    if ([CELL(NSButtonCell) u03ButtonType] == NSButtonTypeRadio && [CELL(NSButtonCell) state] == NSControlStateValueOn) {
        NSView *p = [self superview];
        for (unsigned i = 0; p && i < [p u03SubviewCount]; i++) {
            NSButton *o = (NSButton *)[p u03SubviewAt:i];
            if (o != self && U03IsKind(o, [NSButton class]) && !U03IsKind(o, [NSPopUpButton class]) &&
                [(NSButtonCell *)[o cell] u03ButtonType] == NSButtonTypeRadio && [o action] == [self action])
                [o setState:NSControlStateValueOff];
        }
    }
    return [super sendAction:a to:t];
}
@end

@implementation NSTextField
+ (Class)cellClass { return [NSTextFieldCell class]; }
+ (id)labelWithString:(NSString *)s {
    NSTextField *f = [[NSTextField alloc] initWithFrame:rect(0, 0, 0, 0)];
    [f setStringValue:s];
    [f sizeToFit];
    return f;
}
+ (id)textFieldWithString:(NSString *)s {
    NSTextField *f = [[NSTextField alloc] initWithFrame:rect(0, 0, 0, 0)];
    [f setStringValue:s];
    [f setEditable:YES];
    [f setBezeled:YES];
    [f sizeToFit];
    return f;
}
- (BOOL)isEditable { return [CELL(NSTextFieldCell) isEditable]; }
- (void)setEditable:(BOOL)f { [CELL(NSTextFieldCell) setEditable:f]; }
- (void)setBezeled:(BOOL)f { [CELL(NSTextFieldCell) setBezeled:f]; }
// No field editor yet: an editable field edits its own string in place.
- (void)mouseDown:(NSEvent *)e {
    if (![CELL(NSTextFieldCell) isEditable] || ![CELL(NSTextFieldCell) isEnabled]) { [super mouseDown:e]; return; }
    NSEvent *up = U03NextEvent();
    if (!up || [up type] != NSEventTypeLeftMouseUp) U01Unsupported("u03_text_selection");
    if (!editing && [[self window] makeFirstResponder:self]) {
        editing = YES;
        [CELL(NSTextFieldCell) setHighlighted:YES];
    }
}
- (void)keyDown:(NSEvent *)e {
    if (!editing || [[self window] firstResponder] != self) { [super keyDown:e]; return; }
    const char *s = [[e characters] UTF8String];
    char buf[256];
    const char *old = [[CELL(NSTextFieldCell) stringValue] UTF8String];
    unsigned n = 0;
    while (old && old[n] && n < sizeof buf - 1) buf[n] = old[n], n++;
    for (; s && *s; s++) {
        if (*s == '\r') {
            [self sendAction:[CELL(NSTextFieldCell) action] to:[CELL(NSTextFieldCell) target]];
        } else if (*s == 0x7f) {
            if (n) n--;
        } else if ((unsigned char)*s >= 0x20 && (unsigned char)*s < 0x7f) {
            if (n == sizeof buf - 1) U01Unsupported("u03_text_length");
            buf[n++] = *s;
        } else {
            U01Unsupported("u03_text_key");
        }
    }
    buf[n] = 0;
    [CELL(NSTextFieldCell) setStringValue:[NSString stringWithUTF8String:buf]];
}
- (void)mouseUp:(NSEvent *)e { (void)e; }
@end

@implementation NSSlider
+ (Class)cellClass { return [NSSliderCell class]; }
+ (id)sliderWithValue:(double)v minValue:(double)lo maxValue:(double)hi target:(id)t action:(SEL)a {
    NSSlider *s = [[NSSlider alloc] initWithFrame:rect(0, 0, 0, 0)];
    [[s cell] setMinValue:lo];
    [[s cell] setMaxValue:hi];
    [s setDoubleValue:v];
    [s setTarget:t];
    [s setAction:a];
    [s sizeToFit];
    return s;
}
- (double)minValue { return [CELL(NSSliderCell) minValue]; }
- (double)maxValue { return [CELL(NSSliderCell) maxValue]; }
@end

@implementation NSPopUpButton
+ (Class)cellClass { return [NSPopUpButtonCell class]; }
- (id)initWithFrame:(NSRect)r pullsDown:(BOOL)pulls {
    if (pulls) U01Unsupported("u03_pull_down");
    return [self initWithFrame:r];
}
- (void)addItemWithTitle:(NSString *)s { [CELL(NSPopUpButtonCell) addItemWithTitle:s]; }
- (NSInteger)numberOfItems { return [CELL(NSPopUpButtonCell) numberOfItems]; }
- (NSInteger)indexOfSelectedItem { return [CELL(NSPopUpButtonCell) indexOfSelectedItem]; }
- (void)selectItemAtIndex:(NSInteger)i { [CELL(NSPopUpButtonCell) selectItemAtIndex:i]; }
- (NSString *)titleOfSelectedItem { return [CELL(NSPopUpButtonCell) titleOfSelectedItem]; }
// Press-drag-release chooses at once; a plain click leaves the menu open
// for a second click. Releasing outside every item cancels.
- (void)mouseDown:(NSEvent *)e {
    (void)e;
    if (![CELL(NSPopUpButtonCell) isEnabled] || ![CELL(NSPopUpButtonCell) numberOfItems]) return;
    [CELL(NSPopUpButtonCell) setHighlighted:YES];
    BOOL moved = NO, first = YES;
    for (;;) {
        NSEvent *n = U03NextEvent();
        if (!n) U01Unsupported("u03_tracking_eof");
        NSPoint p = [self convertPoint:[n locationInWindow] fromView:nil];
        NSUInteger t = [n type];
        if (t == NSEventTypeLeftMouseDragged) { moved = YES; continue; }
        if (t == NSEventTypeLeftMouseDown) { first = NO; continue; }
        if (t != NSEventTypeLeftMouseUp) U01Unsupported("u03_menu_event");
        if (first && !moved && inside([self bounds], p)) { first = NO; continue; }
        NSInteger i = [CELL(NSPopUpButtonCell) u03ItemAt:p inView:self];
        [CELL(NSPopUpButtonCell) setHighlighted:NO];
        if (i >= 0) {
            [CELL(NSPopUpButtonCell) selectItemAtIndex:i];
            [self sendAction:[CELL(NSPopUpButtonCell) action] to:[CELL(NSPopUpButtonCell) target]];
        }
        return;
    }
}
@end

@implementation NSSegmentedControl
+ (Class)cellClass { return [NSSegmentedCell class]; }
- (void)setSegmentCount:(NSInteger)n { [CELL(NSSegmentedCell) setSegmentCount:n]; }
- (void)setLabel:(NSString *)s forSegment:(NSInteger)i { [CELL(NSSegmentedCell) setLabel:s forSegment:i]; }
- (void)setTrackingMode:(NSUInteger)m { [CELL(NSSegmentedCell) setTrackingMode:m]; }
- (NSInteger)selectedSegment {
    NSInteger m = [CELL(NSSegmentedCell) u03Momentary];
    return m >= 0 ? m : [CELL(NSSegmentedCell) selectedSegment];
}
- (void)setSelectedSegment:(NSInteger)i { [CELL(NSSegmentedCell) setSelectedSegment:i]; }
- (BOOL)isSelectedForSegment:(NSInteger)i { return [CELL(NSSegmentedCell) isSelectedForSegment:i]; }
@end

@implementation NSStepper
+ (Class)cellClass { return [NSStepperCell class]; }
- (void)setMinValue:(double)v { [CELL(NSStepperCell) setMinValue:v]; }
- (void)setMaxValue:(double)v { [CELL(NSStepperCell) setMaxValue:v]; }
- (void)setIncrement:(double)v { [CELL(NSStepperCell) setIncrement:v]; }
- (void)setValueWraps:(BOOL)f { [CELL(NSStepperCell) setValueWraps:f]; }
@end

@implementation NSImageView
+ (Class)cellClass { return [NSImageCell class]; }
+ (id)imageViewWithImage:(id)img {
    NSImageView *v = [[NSImageView alloc] initWithFrame:rect(0, 0, 0, 0)];
    [v setImage:img];
    [v sizeToFit];
    return v;
}
- (id)image { return [CELL(NSImageCell) image]; }
- (void)setImage:(id)img { [CELL(NSImageCell) setImage:img]; }
// Not editable: clicks go up the responder chain.
- (void)mouseDown:(NSEvent *)e { [next mouseDown:e]; }
@end

@implementation NSProgressIndicator
- (id)initWithFrame:(NSRect)r {
    if ((self = [super initWithFrame:r])) {
        maxValue = 100;
        indeterminate = YES;
    }
    return self;
}
- (double)doubleValue { return value; }
- (void)setDoubleValue:(double)v { value = clamp(v, minValue, maxValue); [self setNeedsDisplay:YES]; }
- (void)incrementBy:(double)d { [self setDoubleValue:value + d]; }
- (void)setMinValue:(double)v { minValue = v; }
- (void)setMaxValue:(double)v { maxValue = v; }
- (BOOL)isIndeterminate { return indeterminate; }
- (void)setIndeterminate:(BOOL)f { indeterminate = f; [self setNeedsDisplay:YES]; }
- (void)setStyle:(NSUInteger)s {
    if (s > NSProgressIndicatorStyleSpinning) U01Unsupported("u03_progress_style");
    style = s;
}
// Animation needs a timer source (run loop); the flag only changes drawing.
- (void)startAnimation:(id)sender { (void)sender; animating = YES; }
- (void)stopAnimation:(id)sender { (void)sender; animating = NO; }
- (void)sizeToFit {
    NSRect f = [self frame];
    if (style == NSProgressIndicatorStyleSpinning) [self setFrameSize:(NSSize){M(spinner_size), M(spinner_size)}];
    else [self setFrameSize:(NSSize){f.size.width, M(bar_height)}];
}
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    NSRect b = [self bounds];
    if (style == NSProgressIndicatorStyleSpinning) {
        if (animating) U03Draw(U03Knob, b, U03Accent, nil);
        return;
    }
    U03Draw(U03Fill, b, U03Track, nil);
    if (indeterminate) {
        if (animating) U03Draw(U03Fill, b, U03Dim, nil);
        return;
    }
    double span = maxValue - minValue;
    U03Draw(U03Fill, rect(0, 0, span > 0 ? b.size.width * (value - minValue) / span : 0, b.size.height), U03Accent, nil);
}
@end

@implementation NSBox
- (id)initWithFrame:(NSRect)r {
    if ((self = [super initWithFrame:r])) {
        title = [[NSString stringWithUTF8String:"Title"] retain];
        titlePosition = NSAtTop;
        NSView *v = [[NSView alloc] initWithFrame:[self u03ContentRect]];
        [self setContentView:v];
        [v release];
    }
    return self;
}
- (void)dealloc {
    [title release];
    [super dealloc];
}
- (NSString *)title { return title; }
- (void)setTitle:(NSString *)s { assign(&title, s); [self setNeedsDisplay:YES]; }
- (void)setBoxType:(NSUInteger)t {
    if (t != NSBoxPrimary && t != NSBoxSeparator) U01Unsupported("u03_box_type");
    boxType = t;
    [content setFrame:[self u03ContentRect]];
}
- (void)setTitlePosition:(NSUInteger)p {
    if (p != NSNoTitle && p != NSAtTop) U01Unsupported("u03_box_title_position");
    titlePosition = p;
    [content setFrame:[self u03ContentRect]];
}
- (NSView *)contentView { return content; }
// The box keeps its content view as a subview; the subview list retains it.
- (void)setContentView:(NSView *)v {
    if (content) U01Unsupported("u03_box_replace_content");
    content = v;
    [v setFrame:[self u03ContentRect]];
    [self addSubview:v];
}
- (NSSize)contentViewMargins { return (NSSize){M(box_margin), M(box_margin)}; }
- (NSRect)u03ContentRect {
    NSRect b = [self bounds];
    double m = M(box_margin), top = titlePosition == NSAtTop && boxType == NSBoxPrimary ? M(box_title) : 0;
    if (boxType == NSBoxSeparator) return rect(0, 0, 0, 0);
    return rect(m, m, b.size.width - 2 * m, b.size.height - 2 * m - top);
}
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    NSRect b = [self bounds];
    if (boxType == NSBoxSeparator) {
        U03Draw(U03Fill, rect(0, b.size.height / 2, b.size.width, 1), U03Track, nil);
        return;
    }
    double top = titlePosition == NSAtTop ? M(box_title) : 0;
    U03Draw(U03Stroke, rect(0, 0, b.size.width, b.size.height - top), U03Track, nil);
    if (top) U03Draw(U03Text, rect(0, b.size.height - top, b.size.width, top), U03Ink, title);
}
@end
