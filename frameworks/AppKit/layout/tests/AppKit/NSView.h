// U07 test stub for U01's NSView (frameworks/AppKit/core, not merged yet).
// Only what the layout engine needs. Methods prefixed tl_ are the adapter the
// layout engine asks U01 to provide (see README "Interface needed from U01").
#import <Foundation/Foundation.h>

#define U07_STUB_MAX_SUBVIEWS 64

@interface NSView : NSObject {
    NSRect _frame;
    NSView *_superview;
    NSView *_subs[U07_STUB_MAX_SUBVIEWS];
    unsigned _nsubs;
    BOOL _flipped;
    const char *_name;
}
- (id)initWithFrame:(NSRect)frame;
- (NSRect)frame;
- (void)setFrame:(NSRect)frame;
- (NSView *)superview;
- (void)addSubview:(NSView *)view;
- (BOOL)isFlipped;
// adapter
- (NSUInteger)tl_subviewCount;
- (NSView *)tl_subviewAtIndex:(NSUInteger)i;
- (const char *)tl_name;
// test-only
- (void)tl_setName:(const char *)name;
- (void)tl_setFlipped:(BOOL)flipped;
@end
