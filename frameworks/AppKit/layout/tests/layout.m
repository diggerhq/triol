// U07 frozen constraint sets. Prints one line per result; check.sh compares
// the output with tests/expected.txt. Expected values are derived by hand from
// the constraint equations (see README); Mac captures are pending.
#import "Layout.h"
#include <stdio.h>
#include <string.h>

@interface Box : NSView {
    NSSize _intrinsic;
}
- (id)initWithIntrinsic:(NSSize)s name:(const char *)n;
@end
@implementation Box
- (id)initWithIntrinsic:(NSSize)s name:(const char *)n {
    self = [super initWithFrame:NSMakeRect(0, 0, 0, 0)];
    _intrinsic = s;
    [self tl_setName:n];
    return self;
}
- (NSSize)intrinsicContentSize { return _intrinsic; }
@end

static const char *current;

static NSView *root(CGFloat w, CGFloat h, BOOL flipped) {
    NSView *r = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, w, h)];
    [r tl_setName:"root"];
    [r tl_setFlipped:flipped];
    return r;
}

static NSView *child(NSView *parent, const char *name) {
    NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 0, 0)];
    [v tl_setName:name];
    [v setTranslatesAutoresizingMaskIntoConstraints:NO];
    [parent addSubview:v];
    return v;
}

static NSView *box(NSView *parent, const char *name, CGFloat w, CGFloat h) {
    NSView *v = [[Box alloc] initWithIntrinsic:NSMakeSize(w, h) name:name];
    [v setTranslatesAutoresizingMaskIntoConstraints:NO];
    if (parent) [parent addSubview:v];
    return v;
}

static NSLayoutConstraint *on(NSLayoutConstraint *c) {
    [c setActive:YES];
    return c;
}

static NSLayoutConstraint *at(NSLayoutConstraint *c, NSLayoutPriority p) {
    [c setPriority:p];
    return on(c);
}

static void frame(NSView *v) {
    NSRect f = [v frame];
    printf("FRAME %s %s %g %g %g %g\n", current, [v tl_name], f.origin.x, f.origin.y, f.size.width,
           f.size.height);
}

static void size(const char *what, NSSize s) { printf("SIZE %s %s %g %g\n", current, what, s.width, s.height); }

// Each case deactivates what it activated so cases stay independent.
static NSLayoutConstraint *made[256];
static unsigned nmade;
static NSLayoutConstraint *keep(NSLayoutConstraint *c) { return made[nmade++] = c; }
static void reset(void) {
    while (nmade) [made[--nmade] setActive:NO];
}
#define ON(c) keep(on(c))
#define AT(c, p) keep(at(c, p))

static void pinEdgesK(NSView *v, NSView *to, CGFloat inset) {
    ON([[v leadingAnchor] constraintEqualToAnchor:[to leadingAnchor] constant:inset]);
    ON([[v trailingAnchor] constraintEqualToAnchor:[to trailingAnchor] constant:-inset]);
    ON([[v topAnchor] constraintEqualToAnchor:[to topAnchor] constant:inset]);
    ON([[v bottomAnchor] constraintEqualToAnchor:[to bottomAnchor] constant:-inset]);
}

static void pinCase(BOOL flipped) {
    current = flipped ? "pin_flipped" : "pin";
    NSView *r = root(400, 300, flipped);
    NSView *a = child(r, "A");
    ON([[a leadingAnchor] constraintEqualToAnchor:[r leadingAnchor] constant:20]);
    ON([[a topAnchor] constraintEqualToAnchor:[r topAnchor] constant:10]);
    ON([[a widthAnchor] constraintEqualToConstant:100]);
    ON([[a heightAnchor] constraintEqualToConstant:50]);
    [r layoutSubtreeIfNeeded];
    frame(a);
    reset();
}

static void huggingCase(const char *name, CGFloat width, NSLayoutPriority lComp) {
    current = name;
    NSView *r = root(width, 100, YES);
    NSView *l = box(r, "label", 80, 20), *f = box(r, "field", 50, 20);
    [f setContentHuggingPriority:249 forOrientation:NSLayoutConstraintOrientationHorizontal];
    [l setContentCompressionResistancePriority:lComp forOrientation:NSLayoutConstraintOrientationHorizontal];
    ON([[l leadingAnchor] constraintEqualToAnchor:[r leadingAnchor] constant:20]);
    ON([[f leadingAnchor] constraintEqualToAnchor:[l trailingAnchor] constant:8]);
    ON([[f trailingAnchor] constraintEqualToAnchor:[r trailingAnchor] constant:-20]);
    ON([[l centerYAnchor] constraintEqualToAnchor:[r centerYAnchor]]);
    ON([[f centerYAnchor] constraintEqualToAnchor:[r centerYAnchor]]);
    [r layoutSubtreeIfNeeded];
    frame(l);
    frame(f);
    reset();
}

static void priorityCase(void) {
    current = "priority";
    NSView *r = root(400, 300, YES);
    NSView *a = child(r, "A");
    ON([[a leadingAnchor] constraintEqualToAnchor:[r leadingAnchor]]);
    ON([[a topAnchor] constraintEqualToAnchor:[r topAnchor]]);
    AT([[a widthAnchor] constraintEqualToConstant:100], 500);
    AT([[a widthAnchor] constraintEqualToConstant:200], 750);
    AT([[a heightAnchor] constraintEqualToConstant:50], 250);
    ON([[a heightAnchor] constraintGreaterThanOrEqualToConstant:80]);
    [r layoutSubtreeIfNeeded];
    frame(a);
    reset();
}

static void multiplierCase(void) {
    current = "multiplier";
    NSView *r = root(400, 300, YES);
    NSView *b = child(r, "B");
    ON([[b widthAnchor] constraintEqualToAnchor:[r widthAnchor] multiplier:0.5]);
    ON([[b heightAnchor] constraintEqualToAnchor:[b widthAnchor] multiplier:0.25 constant:10]);
    ON([[b centerXAnchor] constraintEqualToAnchor:[r centerXAnchor]]);
    ON([[b centerYAnchor] constraintEqualToAnchor:[r centerYAnchor]]);
    [r layoutSubtreeIfNeeded];
    frame(b);
    reset();
}

static void translatedCase(void) {
    current = "autoresizing";
    NSView *r = root(400, 300, NO);
    NSView *c = [[NSView alloc] initWithFrame:NSMakeRect(10, 20, 30, 40)];
    [c tl_setName:"C"];
    [r addSubview:c]; // translatesAutoresizingMaskIntoConstraints stays YES
    NSView *d = child(r, "D");
    ON([[d leadingAnchor] constraintEqualToAnchor:[c trailingAnchor] constant:5]);
    ON([[d topAnchor] constraintEqualToAnchor:[c topAnchor]]);
    ON([[d widthAnchor] constraintEqualToConstant:10]);
    ON([[d heightAnchor] constraintEqualToAnchor:[c heightAnchor]]);
    [r layoutSubtreeIfNeeded];
    frame(c);
    frame(d);
    reset();
}

static void nestedCase(void) {
    current = "nested";
    NSView *r = root(200, 100, YES);
    NSView *p = child(r, "P");
    NSView *q = child(p, "Q");
    pinEdgesK(p, r, 10);
    ON([[q topAnchor] constraintEqualToAnchor:[p topAnchor] constant:5]);
    ON([[q leadingAnchor] constraintEqualToAnchor:[p leadingAnchor] constant:5]);
    ON([[q widthAnchor] constraintEqualToConstant:20]);
    ON([[q heightAnchor] constraintEqualToConstant:10]);
    [r layoutSubtreeIfNeeded];
    frame(p);
    frame(q);
    reset();
}

static NSStackView *stack(NSView *r) {
    NSStackView *s = [[NSStackView alloc] initWithFrame:NSMakeRect(0, 0, 0, 0)];
    [s tl_setName:"stack"];
    [s setTranslatesAutoresizingMaskIntoConstraints:NO];
    [r addSubview:s];
    return s;
}

static void stackFillCase(void) {
    current = "stack_fill";
    NSView *r = root(300, 50, YES);
    NSStackView *s = stack(r);
    pinEdgesK(s, r, 0);
    NSView *l1 = box(nil, "L1", 60, 20), *l2 = box(nil, "L2", 40, 30);
    [l2 setContentHuggingPriority:200 forOrientation:NSLayoutConstraintOrientationHorizontal];
    [s addArrangedSubview:l1];
    [s addArrangedSubview:l2];
    [s setDistribution:NSStackViewDistributionFill];
    [r layoutSubtreeIfNeeded];
    frame(s);
    frame(l1);
    frame(l2);
    reset();
}

static void stackEquallyCase(void) {
    current = "stack_equally";
    NSView *r = root(100, 200, YES);
    NSStackView *s = stack(r);
    pinEdgesK(s, r, 0);
    [s setOrientation:NSUserInterfaceLayoutOrientationVertical];
    [s setDistribution:NSStackViewDistributionFillEqually];
    [s setAlignment:NSLayoutAttributeLeading];
    [s setSpacing:5];
    NSEdgeInsets in = {5, 5, 5, 5};
    [s setEdgeInsets:in];
    const char *names[3] = {"V1", "V2", "V3"};
    NSView *v[3];
    for (int i = 0; i < 3; i++) {
        v[i] = child(s, names[i]);
        [s addArrangedSubview:v[i]];
        ON([[v[i] widthAnchor] constraintEqualToConstant:50]);
    }
    [r layoutSubtreeIfNeeded];
    for (int i = 0; i < 3; i++) frame(v[i]);
    reset();
}

static void stackFittingCase(void) {
    current = "stack_fitting";
    NSStackView *s = [[NSStackView alloc] initWithFrame:NSMakeRect(0, 0, 500, 500)];
    [s tl_setName:"stack"];
    [s addArrangedSubview:box(nil, "a", 50, 20)];
    [s addArrangedSubview:box(nil, "b", 30, 10)];
    size("fittingSize", [s fittingSize]);
}

static void windowCase(void) {
    current = "window";
    NSView *content = root(100, 100, YES);
    NSView *a = child(content, "A");
    pinEdgesK(a, content, 20);
    ON([[a widthAnchor] constraintGreaterThanOrEqualToConstant:200]);
    AT([[a heightAnchor] constraintEqualToConstant:100], 600);
    AT([[a widthAnchor] constraintEqualToConstant:300], 400);
    size("proposed_100x100", TLConstrainedContentSize(content, NSMakeSize(100, 100)));
    size("proposed_1000x1000", TLConstrainedContentSize(content, NSMakeSize(1000, 1000)));
    reset();
}

static void unsatisfiableCase(void) {
    current = "unsatisfiable";
    NSView *r = root(400, 300, YES);
    NSView *a = child(r, "A");
    ON([[a leadingAnchor] constraintEqualToAnchor:[r leadingAnchor]]);
    ON([[a topAnchor] constraintEqualToAnchor:[r topAnchor]]);
    ON([[a heightAnchor] constraintEqualToConstant:10]);
    NSLayoutConstraint *first = ON([[a widthAnchor] constraintEqualToConstant:100]);
    NSLayoutConstraint *second = ON([[a widthAnchor] constraintEqualToConstant:120]);
    [first tl_setName:"width100"];
    [second tl_setName:"width120"];
    fflush(stdout);
    [r layoutSubtreeIfNeeded];
    fflush(stderr);
    frame(a);
    printf("BROKEN %s width100=%d width120=%d\n", current, [first tl_isBroken], [second tl_isBroken]);
    reset();
}

extern int live;

int main(int argc, char **argv) {
    if (argc > 1) {
        // expected traps (negative coverage of unimplemented/invalid entry points)
        NSView *r = root(10, 10, NO);
        NSView *a = child(r, "A");
        if (!strcmp(argv[1], "baseline")) [a firstBaselineAnchor];
        if (!strcmp(argv[1], "mixed_axes"))
            [NSLayoutConstraint constraintWithItem:a attribute:NSLayoutAttributeLeft relatedBy:0 toItem:r
                                         attribute:NSLayoutAttributeTop multiplier:1 constant:0];
        if (!strcmp(argv[1], "leading_left"))
            [[a leadingAnchor] constraintEqualToAnchor:[r leftAnchor]];
        if (!strcmp(argv[1], "proportional")) {
            NSStackView *s = stack(r);
            [s addArrangedSubview:box(nil, "x", 1, 1)];
            [s setDistribution:NSStackViewDistributionFillProportionally];
            [r layoutSubtreeIfNeeded];
        }
        return 0; // reaching here means the trap did not fire
    }
    pinCase(NO);
    pinCase(YES);
    huggingCase("hugging", 300, 750);
    huggingCase("compression", 150, 751);
    priorityCase();
    multiplierCase();
    translatedCase();
    nestedCase();
    stackFillCase();
    stackEquallyCase();
    stackFittingCase();
    windowCase();
    unsatisfiableCase();
    return 0;
}
