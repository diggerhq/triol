// U07: Auto Layout engine, anchors and NSStackView. Original code.
//
// Layout space: one solve per root view. Every view in the root's subtree gets
// four solver variables x, y, w, h in the root's bounds with y growing down
// (Auto Layout's Top is above Bottom and positive constants move down in both
// flipped and unflipped views). Frames are converted back per superview.
#import "Layout.h"
#include "solver.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define TL_MAX_VIEWS 1024

#define TL_MAX_ACTIVE 4096

// ---- per-view side table (NSView ivars belong to U01) ---------------------

typedef struct {
    NSView *view;
    BOOL translates;
    NSLayoutPriority hug[2], comp[2];
} TLInfo;

static TLInfo tlInfo[TL_MAX_VIEWS];
static unsigned tlInfoCount;

static TLInfo *info(NSView *v) {
    for (unsigned i = 0; i < tlInfoCount; i++)
        if (tlInfo[i].view == v) return &tlInfo[i];
    if (tlInfoCount == TL_MAX_VIEWS) U07Unsupported("layout_view_limit");
    TLInfo *n = &tlInfo[tlInfoCount++];
    n->view = v;
    n->translates = YES;
    n->hug[0] = n->hug[1] = NSLayoutPriorityDefaultLow;
    n->comp[0] = n->comp[1] = NSLayoutPriorityDefaultHigh;
    return n;
}

// Active constraints in activation order. The order decides which required
// constraint is broken when a set is unsatisfiable.
static NSLayoutConstraint *tlActive[TL_MAX_ACTIVE];
static unsigned tlActiveCount;

// ---- attributes -----------------------------------------------------------

enum { AX_NONE, AX_X, AX_Y, AX_W, AX_H };

static int axis(NSLayoutAttribute a) {
    switch (a) {
    case NSLayoutAttributeLeft: case NSLayoutAttributeRight:
    case NSLayoutAttributeLeading: case NSLayoutAttributeTrailing:
    case NSLayoutAttributeCenterX:
        return AX_X;
    case NSLayoutAttributeTop: case NSLayoutAttributeBottom: case NSLayoutAttributeCenterY:
        return AX_Y;
    case NSLayoutAttributeWidth:
        return AX_W;
    case NSLayoutAttributeHeight:
        return AX_H;
    case NSLayoutAttributeFirstBaseline: case NSLayoutAttributeLastBaseline:
        U07Unsupported("layout_baseline");
    default:
        return AX_NONE;
    }
}

static int isLeadTrail(NSLayoutAttribute a) {
    return a == NSLayoutAttributeLeading || a == NSLayoutAttributeTrailing;
}
static int isLeftRight(NSLayoutAttribute a) {
    return a == NSLayoutAttributeLeft || a == NSLayoutAttributeRight;
}

static const char *attrName(NSLayoutAttribute a) {
    static const char *n[] = {"notAnAttribute", "left", "right", "top", "bottom", "leading",
                              "trailing", "width", "height", "centerX", "centerY",
                              "lastBaseline", "firstBaseline"};
    return a >= 0 && a <= 12 ? n[a] : "?";
}

static const char *viewName(id v) {
    const char *n = v ? [(NSView *)v tl_name] : NULL;
    return n ? n : "NSView";
}

// Validation mirrors the argument checks AppKit documents. AppKit raises an
// exception; Tirol has no Foundation exceptions yet, so these trap.
static void validate(id v1, NSLayoutAttribute a1, id v2, NSLayoutAttribute a2) {
    int x1 = axis(a1), x2 = axis(a2);
    if (!v1 || x1 == AX_NONE) U07Unsupported("layout_invalid_argument");
    if (!v2) {
        if (a2 != NSLayoutAttributeNotAnAttribute || (x1 != AX_W && x1 != AX_H))
            U07Unsupported("layout_invalid_argument");
        return;
    }
    int loc1 = x1 == AX_X || x1 == AX_Y, loc2 = x2 == AX_X || x2 == AX_Y;
    if (x2 == AX_NONE || loc1 != loc2 || (loc1 && x1 != x2))
        U07Unsupported("layout_invalid_argument");
    if ((isLeadTrail(a1) && isLeftRight(a2)) || (isLeftRight(a1) && isLeadTrail(a2)))
        U07Unsupported("layout_invalid_argument");
}

static double strengthFor(NSLayoutPriority p) {
    if (p >= NSLayoutPriorityRequired) return TL_REQUIRED;
#ifdef U07_MUTATE_FLAT_PRIORITY
    return 1.0; // negative control: priorities ignored
#else
    // Exponential weights so each standard level dominates the ones below it.
    return pow(2.0, (double)p / 50.0);
#endif
}

// ---- NSLayoutConstraint ---------------------------------------------------

@implementation NSLayoutConstraint
+ (id)constraintWithItem:(id)view1
               attribute:(NSLayoutAttribute)attr1
               relatedBy:(NSLayoutRelation)relation
                  toItem:(id)view2
               attribute:(NSLayoutAttribute)attr2
              multiplier:(CGFloat)multiplier
                constant:(CGFloat)c {
    validate(view1, attr1, view2, attr2);
    if (relation < -1 || relation > 1 || !isfinite(multiplier) || !isfinite(c))
        U07Unsupported("layout_invalid_argument");
    if (!view2 && multiplier != 1.0) U07Unsupported("layout_invalid_argument");
    // Caller does not own it: there is no autorelease pool yet, so the
    // constraint lives as long as the process (see README, Stubs).
    NSLayoutConstraint *k = [[self alloc] init];
    k->_first = view1;
    k->_second = view2;
    k->_a1 = attr1;
    k->_a2 = attr2;
    k->_rel = relation;
    k->_mult = multiplier;
    k->_constant = c;
    k->_priority = NSLayoutPriorityRequired;
    return k;
}
- (id)firstItem { return _first; }
- (id)secondItem { return _second; }
- (NSLayoutAttribute)firstAttribute { return _a1; }
- (NSLayoutAttribute)secondAttribute { return _a2; }
- (NSLayoutRelation)relation { return _rel; }
- (CGFloat)multiplier { return _mult; }
- (CGFloat)constant { return _constant; }
- (void)setConstant:(CGFloat)c { _constant = c; }
- (NSLayoutPriority)priority { return _priority; }
- (void)setPriority:(NSLayoutPriority)p {
    if (!(p >= 1 && p <= 1000)) U07Unsupported("layout_invalid_argument");
    // AppKit forbids switching an installed constraint between required and
    // optional.
    if (_active && ((p >= 1000) != (_priority >= 1000)))
        U07Unsupported("layout_invalid_argument");
    _priority = p;
}
- (BOOL)isActive { return _active; }
- (void)setActive:(BOOL)active {
    if (active == _active) return;
    if (active) {
        if (tlActiveCount == TL_MAX_ACTIVE) U07Unsupported("layout_constraint_limit");
        [self retain];
        tlActive[tlActiveCount++] = self;
    } else {
        for (unsigned i = 0; i < tlActiveCount; i++) {
            if (tlActive[i] != self) continue;
            memmove(&tlActive[i], &tlActive[i + 1], (tlActiveCount - i - 1) * sizeof tlActive[0]);
            tlActiveCount--;
            break;
        }
        _broken = NO;
        [self release];
    }
    _active = active;
}
- (const char *)tl_name { return _name; }
- (void)tl_setName:(const char *)name { _name = name; }
- (BOOL)tl_isBroken { return _broken; }
- (void)tl_setBroken:(BOOL)b { _broken = b; }
- (void)tl_describe:(FILE *)f {
    static const char *rel[] = {"<=", "==", ">="};
    fprintf(f, "<NSLayoutConstraint %s: %s.%s %s", _name ? _name : "(unnamed)", viewName(_first),
            attrName(_a1), rel[_rel + 1]);
    if (_second) {
        fprintf(f, " %s.%s", viewName(_second), attrName(_a2));
        if (_mult != 1.0) fprintf(f, " * %g", _mult);
        if (_constant != 0.0) fprintf(f, " %s %g", _constant < 0 ? "-" : "+", fabs(_constant));
    } else {
        fprintf(f, " %g", _constant);
    }
    if (_priority < 1000) fprintf(f, " @%g", _priority);
    fprintf(f, ">\n");
}
@end

// ---- anchors ----------------------------------------------------------------

@implementation NSLayoutAnchor
- (id)tl_initWithItem:(id)item attribute:(NSLayoutAttribute)a {
    _item = item;
    _attr = a;
    return self;
}
- (NSLayoutConstraint *)tl_rel:(NSLayoutRelation)r to:(NSLayoutAnchor *)o mult:(CGFloat)m c:(CGFloat)c {
    // Typed anchor APIs: mixing anchor kinds is a programming error.
    if (!o || [o class] != [self class]) U07Unsupported("layout_invalid_argument");
    return [NSLayoutConstraint constraintWithItem:_item attribute:_attr relatedBy:r
                                           toItem:o->_item attribute:o->_attr
                                       multiplier:m constant:c];
}
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor *)a {
    return [self tl_rel:NSLayoutRelationEqual to:a mult:1 c:0];
}
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor *)a {
    return [self tl_rel:NSLayoutRelationGreaterThanOrEqual to:a mult:1 c:0];
}
- (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor *)a {
    return [self tl_rel:NSLayoutRelationLessThanOrEqual to:a mult:1 c:0];
}
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor *)a constant:(CGFloat)c {
    return [self tl_rel:NSLayoutRelationEqual to:a mult:1 c:c];
}
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor *)a constant:(CGFloat)c {
    return [self tl_rel:NSLayoutRelationGreaterThanOrEqual to:a mult:1 c:c];
}
- (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor *)a constant:(CGFloat)c {
    return [self tl_rel:NSLayoutRelationLessThanOrEqual to:a mult:1 c:c];
}
@end

@implementation NSLayoutXAxisAnchor
@end
@implementation NSLayoutYAxisAnchor
@end
@implementation NSLayoutDimension
- (NSLayoutConstraint *)tl_constant:(CGFloat)c rel:(NSLayoutRelation)r {
    return [NSLayoutConstraint constraintWithItem:_item attribute:_attr relatedBy:r toItem:nil
                                        attribute:NSLayoutAttributeNotAnAttribute
                                       multiplier:1 constant:c];
}
- (NSLayoutConstraint *)constraintEqualToConstant:(CGFloat)c {
    return [self tl_constant:c rel:NSLayoutRelationEqual];
}
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToConstant:(CGFloat)c {
    return [self tl_constant:c rel:NSLayoutRelationGreaterThanOrEqual];
}
- (NSLayoutConstraint *)constraintLessThanOrEqualToConstant:(CGFloat)c {
    return [self tl_constant:c rel:NSLayoutRelationLessThanOrEqual];
}
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)a multiplier:(CGFloat)m {
    return [self tl_rel:NSLayoutRelationEqual to:a mult:m c:0];
}
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)a
                                     multiplier:(CGFloat)m
                                       constant:(CGFloat)c {
    return [self tl_rel:NSLayoutRelationEqual to:a mult:m c:c];
}
@end

static id anchor(Class cls, NSView *v, NSLayoutAttribute a) {
    // Anchors are small value objects; like constraints they live as long as
    // the process until an autorelease pool exists.
    return [[cls alloc] tl_initWithItem:v attribute:a];
}

// ---- the engine -------------------------------------------------------------

typedef struct TLEngine {
    tl_solver *s;
    NSView *views[TL_MAX_VIEWS];
    int var[TL_MAX_VIEWS]; // first of four consecutive: x y w h
    unsigned n;
} TLEngine;

static int indexOf(TLEngine *e, NSView *v) {
    for (unsigned i = 0; i < e->n; i++)
        if (e->views[i] == v) return (int)i;
    return -1;
}

static void collect(TLEngine *e, NSView *v) {
    if (e->n == TL_MAX_VIEWS) U07Unsupported("layout_view_limit");
    e->views[e->n] = v;
    int x = tl_solver_new_var(e->s);
    for (int k = 1; k < 4; k++) tl_solver_new_var(e->s);
    if (x < 0) U07Unsupported("layout_view_limit");
    e->var[e->n++] = x;
    NSUInteger c = [v tl_subviewCount];
    for (NSUInteger i = 0; i < c; i++) collect(e, [v tl_subviewAtIndex:i]);
}

// Append the terms of  k * view.attr  to t; returns the new count.
static size_t terms(TLEngine *e, NSView *v, NSLayoutAttribute a, double k, tl_term *t, size_t n) {
    int i = indexOf(e, v);
    if (i < 0) return (size_t)-1;
    int x = e->var[i], y = x + 1, w = x + 2, h = x + 3;
    switch (a) {
    case NSLayoutAttributeLeft: case NSLayoutAttributeLeading:
        t[n++] = (tl_term){x, k};
        break;
    case NSLayoutAttributeRight: case NSLayoutAttributeTrailing:
        t[n++] = (tl_term){x, k};
        t[n++] = (tl_term){w, k};
        break;
    case NSLayoutAttributeTop:
        t[n++] = (tl_term){y, k};
        break;
    case NSLayoutAttributeBottom:
        t[n++] = (tl_term){y, k};
        t[n++] = (tl_term){h, k};
        break;
    case NSLayoutAttributeCenterX:
        t[n++] = (tl_term){x, k};
        t[n++] = (tl_term){w, k * 0.5};
        break;
    case NSLayoutAttributeCenterY:
        t[n++] = (tl_term){y, k};
        t[n++] = (tl_term){h, k * 0.5};
        break;
    case NSLayoutAttributeWidth:
        t[n++] = (tl_term){w, k};
        break;
    case NSLayoutAttributeHeight:
        t[n++] = (tl_term){h, k};
        break;
    default:
        U07Unsupported("layout_baseline");
    }
    return n;
}

// v1.a1 REL m * v2.a2 + c  at priority p. Returns tl_status, or -1 if an item
// is outside the solved subtree (skipped).
static int relate(TLEngine *e, NSView *v1, NSLayoutAttribute a1, NSLayoutRelation r, NSView *v2,
                  NSLayoutAttribute a2, double m, double c, NSLayoutPriority p) {
    tl_term t[8];
    size_t n = terms(e, v1, a1, 1.0, t, 0);
    if (n == (size_t)-1) return -1;
    if (v2) {
        n = terms(e, v2, a2, -m, t, n);
        if (n == (size_t)-1) return -1;
    }
    enum tl_op op = r < 0 ? TL_LE : r > 0 ? TL_GE : TL_EQ;
    return tl_solver_add(e->s, t, n, -c, op, strengthFor(p));
}

static void must(int status) {
    if (status == TL_OK || status == -1) return;
    if (status == TL_UNSATISFIABLE) U07Unsupported("layout_internal_conflict");
    U07Unsupported(status == TL_OVERFLOW ? "layout_solver_limit" : "layout_solver_failed");
}

// Fixed-frame constraints for views that translate their autoresizing mask.
// Only the default mask (NSViewNotSizable) is modelled: the frame is pinned.
static void addTranslated(TLEngine *e, unsigned i) {
    NSView *v = e->views[i];
    NSView *s = [v superview];
    NSRect f = [v frame];
    if (![s isFlipped]) {
        // v.y = s.y + s.h - f.y - f.h
        must(relate(e, v, NSLayoutAttributeTop, 0, s, NSLayoutAttributeBottom, 1,
                    -f.origin.y - f.size.height, NSLayoutPriorityRequired));
    } else {
        // flipped superview: origin.y is measured from its top
        must(relate(e, v, NSLayoutAttributeTop, 0, s, NSLayoutAttributeTop, 1, f.origin.y,
                    NSLayoutPriorityRequired));
    }
    must(relate(e, v, NSLayoutAttributeLeft, 0, s, NSLayoutAttributeLeft, 1, f.origin.x,
                NSLayoutPriorityRequired));
    must(relate(e, v, NSLayoutAttributeWidth, 0, nil, 0, 1, f.size.width, NSLayoutPriorityRequired));
    must(relate(e, v, NSLayoutAttributeHeight, 0, nil, 0, 1, f.size.height, NSLayoutPriorityRequired));
}

static void addIntrinsic(TLEngine *e, NSView *v) {
    NSSize sz = [v intrinsicContentSize];
    TLInfo *in = info(v);
    double dim[2] = {sz.width, sz.height};
    NSLayoutAttribute attr[2] = {NSLayoutAttributeWidth, NSLayoutAttributeHeight};
    for (int o = 0; o < 2; o++) {
        if (dim[o] == NSViewNoIntrinsicMetric) continue;
        must(relate(e, v, attr[o], NSLayoutRelationLessThanOrEqual, nil, 0, 1, dim[o], in->hug[o]));
        must(relate(e, v, attr[o], NSLayoutRelationGreaterThanOrEqual, nil, 0, 1, dim[o], in->comp[o]));
    }
}

@interface NSStackView (TLEngine)
- (void)tl_addConstraints:(TLEngine *)e;
@end

enum { MODE_LAYOUT, MODE_FITTING, MODE_WINDOW };

// Builds and solves the system for root's subtree. Writes frames of
// descendants when apply is set; returns the solved root size.
static NSSize solve(NSView *root, int mode, NSSize proposed, BOOL apply) {
    TLEngine *e = calloc(1, sizeof *e);
    if (!e || !(e->s = tl_solver_new())) U07Unsupported("layout_out_of_memory");
    collect(e, root);

    // 1. root placement and size
    {
        tl_term t[1] = {{e->var[0], 1.0}};
        must(tl_solver_add(e->s, t, 1, 0, TL_EQ, TL_REQUIRED));
        t[0].var = e->var[0] + 1;
        must(tl_solver_add(e->s, t, 1, 0, TL_EQ, TL_REQUIRED));
    }
    NSSize rs = mode == MODE_LAYOUT ? [root frame].size : mode == MODE_WINDOW ? proposed : NSMakeSize(0, 0);
    NSLayoutPriority rp = mode == MODE_LAYOUT ? NSLayoutPriorityRequired
                          : mode == MODE_WINDOW ? NSLayoutPriorityWindowSizeStayPut
                                                : NSLayoutPriorityFittingSizeCompression;
    must(relate(e, root, NSLayoutAttributeWidth, 0, nil, 0, 1, rs.width, rp));
    must(relate(e, root, NSLayoutAttributeHeight, 0, nil, 0, 1, rs.height, rp));

    // 2. autoresizing-mask translation
    for (unsigned i = 1; i < e->n; i++)
        if (info(e->views[i])->translates) addTranslated(e, i);

    // 3. stack views
    for (unsigned i = 0; i < e->n; i++)
        if ([e->views[i] isKindOfClass:[NSStackView class]]) [(NSStackView *)e->views[i] tl_addConstraints:e];

    // 4. user constraints, in activation order
    for (unsigned j = 0; j < tlActiveCount; j++) {
#ifdef U07_MUTATE_REVERSE_USER
        NSLayoutConstraint *k = tlActive[tlActiveCount - 1 - j]; // negative control
#else
        NSLayoutConstraint *k = tlActive[j];
#endif
        int st = relate(e, [k firstItem], [k firstAttribute], [k relation], [k secondItem],
                        [k secondAttribute], [k multiplier], [k constant], [k priority]);
        if (st == -1) continue;
        [k tl_setBroken:st == TL_UNSATISFIABLE];
        if (st == TL_UNSATISFIABLE) {
            fprintf(stderr, "Unable to simultaneously satisfy constraints:\n    ");
            [k tl_describe:stderr];
            fprintf(stderr, "Will attempt to recover by breaking constraint\n");
            [k tl_describe:stderr];
            continue;
        }
        must(st);
    }

    // 5. intrinsic content size (hugging and compression resistance)
    for (unsigned i = 0; i < e->n; i++) addIntrinsic(e, e->views[i]);

    NSSize out = NSMakeSize(tl_solver_value(e->s, e->var[0] + 2), tl_solver_value(e->s, e->var[0] + 3));
    if (apply) {
        for (unsigned i = 1; i < e->n; i++) {
            NSView *v = e->views[i];
            NSView *s = [v superview];
            int vx = e->var[i], sx = e->var[indexOf(e, s)];
            double x = tl_solver_value(e->s, vx), y = tl_solver_value(e->s, vx + 1);
            double w = tl_solver_value(e->s, vx + 2), h = tl_solver_value(e->s, vx + 3);
            double px = tl_solver_value(e->s, sx), py = tl_solver_value(e->s, sx + 1);
            double ph = tl_solver_value(e->s, sx + 3);
            double fy = [s isFlipped] ? y - py : (py + ph) - (y + h);
            NSRect f = NSMakeRect(x - px, fy, w, h);
            NSRect old = [v frame];
            if (memcmp(&f, &old, sizeof f)) [v setFrame:f];
        }
    }
    tl_solver_free(e->s);
    free(e);
    return out;
}

// ---- NSView (NSConstraintBasedLayout) ---------------------------------------

@implementation NSView (NSConstraintBasedLayout)
- (NSLayoutXAxisAnchor *)leadingAnchor { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttributeLeading); }
- (NSLayoutXAxisAnchor *)trailingAnchor { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttributeTrailing); }
- (NSLayoutXAxisAnchor *)leftAnchor { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttributeLeft); }
- (NSLayoutXAxisAnchor *)rightAnchor { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttributeRight); }
- (NSLayoutXAxisAnchor *)centerXAnchor { return anchor([NSLayoutXAxisAnchor class], self, NSLayoutAttributeCenterX); }
- (NSLayoutYAxisAnchor *)topAnchor { return anchor([NSLayoutYAxisAnchor class], self, NSLayoutAttributeTop); }
- (NSLayoutYAxisAnchor *)bottomAnchor { return anchor([NSLayoutYAxisAnchor class], self, NSLayoutAttributeBottom); }
- (NSLayoutYAxisAnchor *)centerYAnchor { return anchor([NSLayoutYAxisAnchor class], self, NSLayoutAttributeCenterY); }
- (NSLayoutYAxisAnchor *)firstBaselineAnchor { U07Unsupported("layout_baseline"); }
- (NSLayoutYAxisAnchor *)lastBaselineAnchor { U07Unsupported("layout_baseline"); }
- (NSLayoutDimension *)widthAnchor { return anchor([NSLayoutDimension class], self, NSLayoutAttributeWidth); }
- (NSLayoutDimension *)heightAnchor { return anchor([NSLayoutDimension class], self, NSLayoutAttributeHeight); }
- (void)addConstraint:(NSLayoutConstraint *)c { [c setActive:YES]; }
- (void)removeConstraint:(NSLayoutConstraint *)c { [c setActive:NO]; }
- (BOOL)translatesAutoresizingMaskIntoConstraints { return info(self)->translates; }
- (void)setTranslatesAutoresizingMaskIntoConstraints:(BOOL)flag { info(self)->translates = flag; }
- (NSSize)intrinsicContentSize { return NSMakeSize(NSViewNoIntrinsicMetric, NSViewNoIntrinsicMetric); }
- (void)invalidateIntrinsicContentSize {} // every pass re-reads it
- (NSLayoutPriority)contentHuggingPriorityForOrientation:(NSLayoutConstraintOrientation)o {
    return info(self)->hug[o ? 1 : 0];
}
- (void)setContentHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o {
    info(self)->hug[o ? 1 : 0] = p;
}
- (NSLayoutPriority)contentCompressionResistancePriorityForOrientation:(NSLayoutConstraintOrientation)o {
    return info(self)->comp[o ? 1 : 0];
}
- (void)setContentCompressionResistancePriority:(NSLayoutPriority)p
                                 forOrientation:(NSLayoutConstraintOrientation)o {
    info(self)->comp[o ? 1 : 0] = p;
}
- (NSSize)fittingSize { return solve(self, MODE_FITTING, NSMakeSize(0, 0), NO); }
- (void)layoutSubtreeIfNeeded { solve(self, MODE_LAYOUT, NSMakeSize(0, 0), YES); }
@end

NSSize TLConstrainedContentSize(NSView *contentView, NSSize proposed) {
    return solve(contentView, MODE_WINDOW, proposed, NO);
}

// ---- NSStackView ------------------------------------------------------------

@implementation NSStackView
- (id)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    _orientation = NSUserInterfaceLayoutOrientationHorizontal;
    _distribution = NSStackViewDistributionGravityAreas;
    _spacing = 8.0;
    _hug[0] = _hug[1] = NSLayoutPriorityDefaultLow;
    return self;
}
- (void)addArrangedSubview:(NSView *)v {
    if (_narranged == U07_STUB_MAX_SUBVIEWS) U07Unsupported("layout_view_limit");
    if ([v superview] != self) [self addSubview:v];
    [v setTranslatesAutoresizingMaskIntoConstraints:NO];
    _arranged[_narranged++] = v;
}
- (NSUInteger)tl_arrangedCount { return _narranged; }
- (NSUserInterfaceLayoutOrientation)orientation { return _orientation; }
- (void)setOrientation:(NSUserInterfaceLayoutOrientation)o { _orientation = o; }
- (NSLayoutAttribute)alignment {
    if (_alignmentSet) return _alignment;
    return _orientation == NSUserInterfaceLayoutOrientationHorizontal ? NSLayoutAttributeCenterY
                                                                      : NSLayoutAttributeCenterX;
}
- (void)setAlignment:(NSLayoutAttribute)a {
    _alignment = a;
    _alignmentSet = YES;
}
- (NSStackViewDistribution)distribution { return _distribution; }
- (void)setDistribution:(NSStackViewDistribution)d { _distribution = d; }
- (CGFloat)spacing { return _spacing; }
- (void)setSpacing:(CGFloat)s { _spacing = s; }
- (NSEdgeInsets)edgeInsets { return _insets; }
- (void)setEdgeInsets:(NSEdgeInsets)e { _insets = e; }
- (NSLayoutPriority)huggingPriorityForOrientation:(NSLayoutConstraintOrientation)o { return _hug[o ? 1 : 0]; }
- (void)setHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o {
    _hug[o ? 1 : 0] = p;
}

- (void)tl_addConstraints:(TLEngine *)e {
    if (!_narranged) return;
    BOOL h = _orientation == NSUserInterfaceLayoutOrientationHorizontal;
    NSLayoutAttribute L = h ? NSLayoutAttributeLeading : NSLayoutAttributeTop;
    NSLayoutAttribute T = h ? NSLayoutAttributeTrailing : NSLayoutAttributeBottom;
    NSLayoutAttribute D = h ? NSLayoutAttributeWidth : NSLayoutAttributeHeight;
    NSLayoutAttribute CL = h ? NSLayoutAttributeTop : NSLayoutAttributeLeading;
    NSLayoutAttribute CT = h ? NSLayoutAttributeBottom : NSLayoutAttributeTrailing;
    NSLayoutAttribute CC = h ? NSLayoutAttributeCenterY : NSLayoutAttributeCenterX;
    double start = h ? _insets.left : _insets.top, end = h ? _insets.right : _insets.bottom;
    double cstart = h ? _insets.top : _insets.left, cend = h ? _insets.bottom : _insets.right;
    NSLayoutPriority R = NSLayoutPriorityRequired;
    NSLayoutPriority mainHug = _hug[h ? 0 : 1], crossHug = _hug[h ? 1 : 0];

    switch (_distribution) {
    case NSStackViewDistributionGravityAreas: case NSStackViewDistributionFill:
    case NSStackViewDistributionFillEqually: case NSStackViewDistributionEqualSpacing:
        break;
    default:
        U07Unsupported("stack_distribution");
    }
    NSView **v = _arranged;
    unsigned n = _narranged;

    // main axis
    must(relate(e, v[0], L, 0, self, L, 1, start, R));
    for (unsigned i = 1; i < n; i++) {
        if (_distribution == NSStackViewDistributionEqualSpacing) {
            must(relate(e, v[i], L, 1, v[i - 1], T, 1, _spacing, R));
            if (i > 1) {
                // (v[i].L - v[i-1].T) == (v[1].L - v[0].T)
                tl_term t[8];
                size_t k = terms(e, v[i], L, 1, t, 0);
                k = terms(e, v[i - 1], T, -1, t, k);
                k = terms(e, v[1], L, -1, t, k);
                k = terms(e, v[0], T, 1, t, k);
                must(tl_solver_add(e->s, t, k, 0, TL_EQ, TL_REQUIRED));
            }
        } else {
            must(relate(e, v[i], L, 0, v[i - 1], T, 1, _spacing, R));
        }
        if (_distribution == NSStackViewDistributionFillEqually)
            must(relate(e, v[i], D, 0, v[0], D, 1, 0, R));
    }
    if (_distribution == NSStackViewDistributionGravityAreas) {
        must(relate(e, v[n - 1], T, -1, self, T, 1, -end, R));
        // the stack hugs its content; gravity leaves arranged views unstretched
        must(relate(e, self, D, 0, nil, 0, 1, start + end, mainHug));
    } else {
        must(relate(e, v[n - 1], T, 0, self, T, 1, -end, R));
    }

    // cross axis
    NSLayoutAttribute a = [self alignment];
    int edge; // -1 start edge, 0 centre, 1 end edge, 2 none
    if (a == CC) edge = 0;
    else if (a == CL || (!h && a == NSLayoutAttributeLeft)) edge = -1;
    else if (a == CT || (!h && a == NSLayoutAttributeRight)) edge = 1;
    else if (a == NSLayoutAttributeNotAnAttribute) edge = 2;
    else U07Unsupported("stack_alignment");
    NSLayoutAttribute cl = edge == -1 ? a : CL, ct = edge == 1 ? a : CT;
    for (unsigned i = 0; i < n; i++) {
        must(relate(e, v[i], cl, 1, self, cl, 1, cstart, R));
        must(relate(e, v[i], ct, -1, self, ct, 1, -cend, R));
        if (edge == 0) must(relate(e, v[i], CC, 0, self, CC, 1, 0, R));
        if (edge == -1) must(relate(e, v[i], cl, 0, self, cl, 1, cstart, R));
        if (edge == 1) must(relate(e, v[i], ct, 0, self, ct, 1, -cend, R));
    }
    // Cross-axis hugging: shrink toward the largest arranged view. It acts on
    // the stack's own size only, so it never stretches an arranged view.
    must(relate(e, self, h ? NSLayoutAttributeHeight : NSLayoutAttributeWidth, 0, nil, 0, 1,
                cstart + cend, crossHug));
}
@end
