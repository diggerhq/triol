#import <AppKit/NSParagraphStyle.h>
typedef NSString *NSTextTabOptionKey;
typedef NSUInteger NSTextTabType;
enum { NSLeftTabStopType, NSRightTabStopType, NSCenterTabStopType, NSDecimalTabStopType };
@interface NSTextTab : NSObject {
    NSTextAlignment _alignment;
    CGFloat _location;
    NSDictionary *_options;
}
- (instancetype)initWithType:(NSTextTabType)type location:(CGFloat)x;
- (NSTextTabType)tabStopType;
- (CGFloat)location;
- (NSTextAlignment)alignment;
- (NSDictionary *)options;
- (NSComparisonResult)compare:(NSTextTab *)other;
@end
