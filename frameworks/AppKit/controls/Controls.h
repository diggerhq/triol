// U03 · NSControl/NSCell and the first control set. Original code.
// Manual reference counting, single UI thread. See README.md.
#import "Core.h"

// Event types and masks (public AppKit values).
enum {
    NSEventTypeLeftMouseDown = 1,
    NSEventTypeLeftMouseUp = 2,
    NSEventTypeLeftMouseDragged = 6,
    NSEventTypeKeyDown = 10,
    NSEventTypePeriodic = 16,
};
enum {
    NSEventMaskLeftMouseDown = 1UL << 1,
    NSEventMaskLeftMouseUp = 1UL << 2,
    NSEventMaskLeftMouseDragged = 1UL << 6,
    NSEventMaskPeriodic = 1UL << 16,
};
enum { NSControlStateValueMixed = -1, NSControlStateValueOff = 0, NSControlStateValueOn = 1 };
typedef enum {
    NSButtonTypeMomentaryLight = 0,
    NSButtonTypePushOnPushOff = 1,
    NSButtonTypeToggle = 2,
    NSButtonTypeSwitch = 3,
    NSButtonTypeRadio = 4,
    NSButtonTypeMomentaryChange = 5,
    NSButtonTypeOnOff = 6,
    NSButtonTypeMomentaryPushIn = 7,
    NSButtonTypeAccelerator = 8,
    NSButtonTypeMultiLevelAccelerator = 9,
} NSButtonType;
enum { NSBezelStyleRounded = 1, NSBezelStyleRegularSquare = 2 };
enum { NSSegmentSwitchTrackingSelectOne = 0, NSSegmentSwitchTrackingSelectAny = 1,
       NSSegmentSwitchTrackingMomentary = 2 };
enum { NSProgressIndicatorStyleBar = 0, NSProgressIndicatorStyleSpinning = 1 };
enum { NSBoxPrimary = 0, NSBoxSeparator = 2, NSBoxCustom = 4 };
enum { NSNoTitle = 0, NSAtTop = 2 };

// Private ports, bound by the integrator (U01 run loop, text system, renderer).
// U03NextEvent: the tracking loop's nextEventMatchingMask:(up|dragged|down).
NSEvent *U03NextEvent(void);
// U03TextWidth: advance of a single-line string in the regular system font.
double U03TextWidth(NSString *s);
// U03Draw: one primitive in the coordinates of the view being drawn.
typedef enum { U03Fill, U03Stroke, U03Bezel, U03Text, U03Check, U03Dot, U03Dash,
               U03Arrows, U03Knob, U03Image } U03Op;
typedef enum { U03Face, U03Pressed, U03Accent, U03Track, U03Ink, U03Dim, U03Field } U03Role;
void U03Draw(U03Op op, NSRect r, U03Role role, NSString *text);

@interface NSCell : U01Object {
    NSString *title;
    NSView *view;
    id image;
    NSInteger state, tag;
    double value;
    NSUInteger sendMask;
    BOOL disabled, highlighted, editable, continuous, mixed, bordered, bezeled;
}
- (id)initTextCell:(NSString *)s;
- (id)initImageCell:(id)img;
- (NSString *)title;
- (void)setTitle:(NSString *)s;
- (NSString *)stringValue;
- (void)setStringValue:(NSString *)s;
- (double)doubleValue;
- (void)setDoubleValue:(double)v;
- (NSInteger)integerValue;
- (NSInteger)state;
- (void)setState:(NSInteger)s;
- (NSInteger)nextState;
- (void)setNextState;
- (BOOL)allowsMixedState;
- (void)setAllowsMixedState:(BOOL)f;
- (BOOL)isEnabled;
- (void)setEnabled:(BOOL)f;
- (BOOL)isHighlighted;
- (void)setHighlighted:(BOOL)f;
- (BOOL)isEditable;
- (void)setEditable:(BOOL)f;
- (BOOL)isContinuous;
- (void)setContinuous:(BOOL)f;
- (BOOL)isBordered;
- (void)setBordered:(BOOL)f;
- (BOOL)isBezeled;
- (void)setBezeled:(BOOL)f;
- (NSInteger)tag;
- (void)setTag:(NSInteger)t;
- (id)image;
- (void)setImage:(id)img;
- (id)target;
- (void)setTarget:(id)t;
- (SEL)action;
- (void)setAction:(SEL)a;
- (NSUInteger)sendActionOn:(NSUInteger)mask;
- (NSView *)controlView;
- (void)setControlView:(NSView *)v;
- (NSSize)cellSize;
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v;
- (BOOL)startTrackingAt:(NSPoint)p inView:(NSView *)v;
- (BOOL)continueTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v;
- (void)stopTracking:(NSPoint)last at:(NSPoint)p inView:(NSView *)v mouseIsUp:(BOOL)up;
- (BOOL)trackMouse:(NSEvent *)e inRect:(NSRect)r ofView:(NSView *)v untilMouseUp:(BOOL)untilUp;
+ (BOOL)prefersTrackingUntilMouseUp;
@end

@interface NSActionCell : NSCell {
    id target;
    SEL action;
}
@end

@interface NSButtonCell : NSActionCell {
    NSButtonType type;
    NSUInteger bezelStyle;
}
- (void)setButtonType:(NSButtonType)t;
- (NSButtonType)u03ButtonType;
- (NSUInteger)bezelStyle;
- (void)setBezelStyle:(NSUInteger)s;
@end

@interface NSTextFieldCell : NSActionCell {
    BOOL selectable, drawsBackground;
}
@end

@interface NSSliderCell : NSActionCell {
    double minValue, maxValue;
}
- (double)minValue;
- (void)setMinValue:(double)v;
- (double)maxValue;
- (void)setMaxValue:(double)v;
@end

@interface NSPopUpButtonCell : NSButtonCell {
    NSString *items[32];
    unsigned itemCount;
    NSInteger selected;
}
- (void)addItemWithTitle:(NSString *)s;
- (NSInteger)numberOfItems;
- (NSInteger)indexOfSelectedItem;
- (void)selectItemAtIndex:(NSInteger)i;
- (NSString *)titleOfSelectedItem;
@end

@interface NSSegmentedCell : NSActionCell {
    NSString *labels[16];
    double widths[16];
    BOOL chosen[16];
    NSUInteger segments, tracking;
    NSInteger pressed, lastSelected;
}
- (void)setSegmentCount:(NSInteger)n;
- (NSInteger)segmentCount;
- (void)setLabel:(NSString *)s forSegment:(NSInteger)i;
- (void)setWidth:(double)w forSegment:(NSInteger)i;
- (double)widthForSegment:(NSInteger)i;
- (void)setTrackingMode:(NSUInteger)m;
- (void)setSelected:(BOOL)f forSegment:(NSInteger)i;
- (BOOL)isSelectedForSegment:(NSInteger)i;
- (NSInteger)selectedSegment;
- (void)setSelectedSegment:(NSInteger)i;
@end

@interface NSStepperCell : NSActionCell {
    double minValue, maxValue, increment;
    BOOL wraps, autorepeat;
    int pressedPart;
}
- (void)setMinValue:(double)v;
- (void)setMaxValue:(double)v;
- (double)maxValue;
- (void)setIncrement:(double)v;
- (void)setValueWraps:(BOOL)f;
- (BOOL)valueWraps;
@end

@interface NSImageCell : NSCell
@end

@interface NSControl : NSView {
    NSCell *cell;
}
+ (Class)cellClass;
- (id)cell;
- (void)setCell:(NSCell *)c;
- (id)target;
- (void)setTarget:(id)t;
- (SEL)action;
- (void)setAction:(SEL)a;
- (BOOL)sendAction:(SEL)a to:(id)t;
- (NSUInteger)sendActionOn:(NSUInteger)mask;
- (BOOL)isEnabled;
- (void)setEnabled:(BOOL)f;
- (BOOL)isContinuous;
- (void)setContinuous:(BOOL)f;
- (NSInteger)tag;
- (void)setTag:(NSInteger)t;
- (NSString *)stringValue;
- (void)setStringValue:(NSString *)s;
- (double)doubleValue;
- (void)setDoubleValue:(double)v;
- (NSInteger)integerValue;
- (NSSize)intrinsicContentSize;
- (void)sizeToFit;
@end

@interface NSButton : NSControl
+ (id)buttonWithTitle:(NSString *)t target:(id)target action:(SEL)a;
+ (id)checkboxWithTitle:(NSString *)t target:(id)target action:(SEL)a;
+ (id)radioButtonWithTitle:(NSString *)t target:(id)target action:(SEL)a;
- (void)setButtonType:(NSButtonType)t;
- (NSString *)title;
- (void)setTitle:(NSString *)s;
- (NSInteger)state;
- (void)setState:(NSInteger)s;
- (void)setAllowsMixedState:(BOOL)f;
- (void)setBezelStyle:(NSUInteger)s;
@end

@interface NSTextField : NSControl {
    BOOL editing;
}
+ (id)labelWithString:(NSString *)s;
+ (id)textFieldWithString:(NSString *)s;
- (BOOL)isEditable;
- (void)setEditable:(BOOL)f;
- (void)setBezeled:(BOOL)f;
@end

@interface NSSlider : NSControl
+ (id)sliderWithValue:(double)v minValue:(double)lo maxValue:(double)hi target:(id)t action:(SEL)a;
- (double)minValue;
- (double)maxValue;
@end

@interface NSPopUpButton : NSButton
- (id)initWithFrame:(NSRect)r pullsDown:(BOOL)pulls;
- (void)addItemWithTitle:(NSString *)s;
- (NSInteger)numberOfItems;
- (NSInteger)indexOfSelectedItem;
- (void)selectItemAtIndex:(NSInteger)i;
- (NSString *)titleOfSelectedItem;
@end

@interface NSSegmentedControl : NSControl
- (void)setSegmentCount:(NSInteger)n;
- (void)setLabel:(NSString *)s forSegment:(NSInteger)i;
- (void)setTrackingMode:(NSUInteger)m;
- (NSInteger)selectedSegment;
- (void)setSelectedSegment:(NSInteger)i;
- (BOOL)isSelectedForSegment:(NSInteger)i;
@end

@interface NSStepper : NSControl
- (void)setMinValue:(double)v;
- (void)setMaxValue:(double)v;
- (void)setIncrement:(double)v;
- (void)setValueWraps:(BOOL)f;
@end

@interface NSImageView : NSControl
+ (id)imageViewWithImage:(id)img;
- (id)image;
- (void)setImage:(id)img;
@end

@interface NSProgressIndicator : NSView {
    double minValue, maxValue, value;
    NSUInteger style;
    BOOL indeterminate, animating;
}
- (double)doubleValue;
- (void)setDoubleValue:(double)v;
- (void)incrementBy:(double)d;
- (void)setMinValue:(double)v;
- (void)setMaxValue:(double)v;
- (BOOL)isIndeterminate;
- (void)setIndeterminate:(BOOL)f;
- (void)setStyle:(NSUInteger)s;
- (void)startAnimation:(id)sender;
- (void)stopAnimation:(id)sender;
- (void)sizeToFit;
@end

@interface NSBox : NSView {
    NSString *title;
    NSView *content;
    NSUInteger boxType, titlePosition;
}
- (NSString *)title;
- (void)setTitle:(NSString *)s;
- (void)setBoxType:(NSUInteger)t;
- (void)setTitlePosition:(NSUInteger)p;
- (NSView *)contentView;
- (void)setContentView:(NSView *)v;
- (NSSize)contentViewMargins;
- (NSRect)u03ContentRect;
@end

// Per-size metrics (regular control size) used for frames. See metrics.tsv.
double U03Metric(const char *name);
