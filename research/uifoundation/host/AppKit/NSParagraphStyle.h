// Host declarations only. GNUstep GUI supplies the paragraph class.
#import <Foundation/Foundation.h>
typedef NSInteger NSTextAlignment;
enum { NSTextAlignmentLeft, NSTextAlignmentRight, NSTextAlignmentCenter,
       NSTextAlignmentJustified, NSTextAlignmentNatural };
enum { NSWritingDirectionRightToLeft = 1 };
@interface NSParagraphStyle : NSObject
+ (instancetype)defaultParagraphStyle;
- (NSInteger)baseWritingDirection;
@end
