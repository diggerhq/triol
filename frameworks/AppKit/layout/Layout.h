// U07: Auto Layout and stack views for Tirol's AppKit.
// Interface names and enum values follow Apple's public AppKit documentation
// (interface facts only). NSArray/NSString-based entry points wait for the
// Foundation tickets; their C-typed stand-ins are prefixed tl_.
#import <AppKit/NSView.h>

typedef float NSLayoutPriority;
static const NSLayoutPriority NSLayoutPriorityRequired = 1000;
static const NSLayoutPriority NSLayoutPriorityDefaultHigh = 750;
static const NSLayoutPriority NSLayoutPriorityDragThatCanResizeWindow = 510;
static const NSLayoutPriority NSLayoutPriorityWindowSizeStayPut = 500;
static const NSLayoutPriority NSLayoutPriorityDragThatCannotResizeWindow = 490;
static const NSLayoutPriority NSLayoutPriorityDefaultLow = 250;
static const NSLayoutPriority NSLayoutPriorityFittingSizeCompression = 50;

typedef NSInteger NSLayoutRelation;
enum {
    NSLayoutRelationLessThanOrEqual = -1,
    NSLayoutRelationEqual = 0,
    NSLayoutRelationGreaterThanOrEqual = 1,
};

typedef NSInteger NSLayoutAttribute;
enum {
    NSLayoutAttributeNotAnAttribute = 0,
    NSLayoutAttributeLeft = 1,
    NSLayoutAttributeRight = 2,
    NSLayoutAttributeTop = 3,
    NSLayoutAttributeBottom = 4,
    NSLayoutAttributeLeading = 5,
    NSLayoutAttributeTrailing = 6,
    NSLayoutAttributeWidth = 7,
    NSLayoutAttributeHeight = 8,
    NSLayoutAttributeCenterX = 9,
    NSLayoutAttributeCenterY = 10,
    NSLayoutAttributeLastBaseline = 11,
    NSLayoutAttributeFirstBaseline = 12,
};

typedef NSInteger NSLayoutConstraintOrientation;
enum {
    NSLayoutConstraintOrientationHorizontal = 0,
    NSLayoutConstraintOrientationVertical = 1,
};

typedef NSInteger NSUserInterfaceLayoutOrientation;
enum {
    NSUserInterfaceLayoutOrientationHorizontal = 0,
    NSUserInterfaceLayoutOrientationVertical = 1,
};

typedef NSInteger NSStackViewDistribution;
enum {
    NSStackViewDistributionGravityAreas = -1,
    NSStackViewDistributionFill = 0,
    NSStackViewDistributionFillEqually = 1,
    NSStackViewDistributionFillProportionally = 2,
    NSStackViewDistributionEqualSpacing = 3,
    NSStackViewDistributionEqualCentering = 4,
};

#define NSViewNoIntrinsicMetric ((CGFloat)-1)

@interface NSLayoutConstraint : NSObject {
    id _first, _second;
    NSLayoutAttribute _a1, _a2;
    NSLayoutRelation _rel;
    CGFloat _mult, _constant;
    NSLayoutPriority _priority;
    BOOL _active, _broken;
    const char *_name;
}
+ (id)constraintWithItem:(id)view1
               attribute:(NSLayoutAttribute)attr1
               relatedBy:(NSLayoutRelation)relation
                  toItem:(id)view2
               attribute:(NSLayoutAttribute)attr2
              multiplier:(CGFloat)multiplier
                constant:(CGFloat)c;
- (id)firstItem;
- (id)secondItem;
- (NSLayoutAttribute)firstAttribute;
- (NSLayoutAttribute)secondAttribute;
- (NSLayoutRelation)relation;
- (CGFloat)multiplier;
- (CGFloat)constant;
- (void)setConstant:(CGFloat)c;
- (NSLayoutPriority)priority;
- (void)setPriority:(NSLayoutPriority)p;
- (BOOL)isActive;
- (void)setActive:(BOOL)active;
// Stand-in for -identifier (NSString) until Foundation lands.
- (const char *)tl_name;
- (void)tl_setName:(const char *)name;
// YES when the last layout pass broke this constraint to recover.
- (BOOL)tl_isBroken;
@end

@class NSLayoutConstraint;

@interface NSLayoutAnchor : NSObject {
    id _item;
    NSLayoutAttribute _attr;
}
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor *)anchor;
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor *)anchor;
- (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor *)anchor;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutAnchor *)anchor constant:(CGFloat)c;
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToAnchor:(NSLayoutAnchor *)anchor constant:(CGFloat)c;
- (NSLayoutConstraint *)constraintLessThanOrEqualToAnchor:(NSLayoutAnchor *)anchor constant:(CGFloat)c;
@end
@interface NSLayoutXAxisAnchor : NSLayoutAnchor
@end
@interface NSLayoutYAxisAnchor : NSLayoutAnchor
@end
@interface NSLayoutDimension : NSLayoutAnchor
- (NSLayoutConstraint *)constraintEqualToConstant:(CGFloat)c;
- (NSLayoutConstraint *)constraintGreaterThanOrEqualToConstant:(CGFloat)c;
- (NSLayoutConstraint *)constraintLessThanOrEqualToConstant:(CGFloat)c;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)anchor multiplier:(CGFloat)m;
- (NSLayoutConstraint *)constraintEqualToAnchor:(NSLayoutDimension *)anchor
                                     multiplier:(CGFloat)m
                                       constant:(CGFloat)c;
@end

@interface NSView (NSConstraintBasedLayout)
- (NSLayoutXAxisAnchor *)leadingAnchor;
- (NSLayoutXAxisAnchor *)trailingAnchor;
- (NSLayoutXAxisAnchor *)leftAnchor;
- (NSLayoutXAxisAnchor *)rightAnchor;
- (NSLayoutXAxisAnchor *)centerXAnchor;
- (NSLayoutYAxisAnchor *)topAnchor;
- (NSLayoutYAxisAnchor *)bottomAnchor;
- (NSLayoutYAxisAnchor *)centerYAnchor;
- (NSLayoutYAxisAnchor *)firstBaselineAnchor; // traps: layout_baseline
- (NSLayoutYAxisAnchor *)lastBaselineAnchor;  // traps: layout_baseline
- (NSLayoutDimension *)widthAnchor;
- (NSLayoutDimension *)heightAnchor;
- (void)addConstraint:(NSLayoutConstraint *)c;
- (void)removeConstraint:(NSLayoutConstraint *)c;
- (BOOL)translatesAutoresizingMaskIntoConstraints;
- (void)setTranslatesAutoresizingMaskIntoConstraints:(BOOL)flag;
- (NSSize)intrinsicContentSize;
- (void)invalidateIntrinsicContentSize;
- (NSLayoutPriority)contentHuggingPriorityForOrientation:(NSLayoutConstraintOrientation)o;
- (void)setContentHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o;
- (NSLayoutPriority)contentCompressionResistancePriorityForOrientation:(NSLayoutConstraintOrientation)o;
- (void)setContentCompressionResistancePriority:(NSLayoutPriority)p
                                 forOrientation:(NSLayoutConstraintOrientation)o;
- (NSSize)fittingSize;
- (void)layoutSubtreeIfNeeded;
@end

@interface NSStackView : NSView {
    NSView *_arranged[U07_STUB_MAX_SUBVIEWS];
    unsigned _narranged;
    NSUserInterfaceLayoutOrientation _orientation;
    NSLayoutAttribute _alignment;
    BOOL _alignmentSet;
    NSStackViewDistribution _distribution;
    CGFloat _spacing;
    NSEdgeInsets _insets;
    NSLayoutPriority _hug[2];
}
- (void)addArrangedSubview:(NSView *)view;
- (NSUInteger)tl_arrangedCount;
- (NSUserInterfaceLayoutOrientation)orientation;
- (void)setOrientation:(NSUserInterfaceLayoutOrientation)o;
- (NSLayoutAttribute)alignment;
- (void)setAlignment:(NSLayoutAttribute)a;
- (NSStackViewDistribution)distribution;
- (void)setDistribution:(NSStackViewDistribution)d;
- (CGFloat)spacing;
- (void)setSpacing:(CGFloat)s;
- (NSEdgeInsets)edgeInsets;
- (void)setEdgeInsets:(NSEdgeInsets)e;
- (NSLayoutPriority)huggingPriorityForOrientation:(NSLayoutConstraintOrientation)o;
- (void)setHuggingPriority:(NSLayoutPriority)p forOrientation:(NSLayoutConstraintOrientation)o;
@end

// Constraint-based window sizing, for U01's NSWindow: the content size the
// constraints give when the window proposes `proposed` at
// NSLayoutPriorityWindowSizeStayPut. Constraints above 500 move the window;
// those below it do not.
NSSize TLConstrainedContentSize(NSView *contentView, NSSize proposed);

// Supplied by the runtime. Must report a kernel-visible unsupported operation.
_Noreturn void U07Unsupported(const char *reason);
