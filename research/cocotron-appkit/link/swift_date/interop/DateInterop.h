// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>

double CFAbsoluteTimeGetCurrent(void);

@interface NSDate : NSObject
- (nonnull instancetype)initWithTimeIntervalSinceReferenceDate:(double)seconds;
@property (readonly) double timeIntervalSinceReferenceDate;
@end

// Use Objective-C directly to avoid a dependency on the Swift NSString overlay.
@class NSString;
@interface NSFormatter : NSObject
@end
@interface NSDateFormatter : NSFormatter
- (nonnull instancetype)init;
- (void)setLocalizedDateFormatFromTemplate:(NSString * _Nonnull)format;
- (NSString * _Nullable)stringFromDate:(NSDate * _Nonnull)date;
@end

@protocol TirolDateText
- (const char * _Nullable)UTF8String;
@end

static inline NSObject * _Nullable TirolDateAbbreviated(NSDate * _Nonnull date) {
    NSDateFormatter *formatter = [[NSDateFormatter alloc] init];
    [formatter setLocalizedDateFormatFromTemplate:@"yMMMd"];
    NSString *text = [formatter stringFromDate:date];
#if !__has_feature(objc_arc)
    [formatter release];
#endif
    return (NSObject *)text;
}

static inline const char * _Nullable TirolDateUTF8(NSObject * _Nonnull text) {
    return [(id<TirolDateText>)text UTF8String];
}
