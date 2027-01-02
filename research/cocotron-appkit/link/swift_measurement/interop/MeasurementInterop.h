// SPDX-License-Identifier: Apache-2.0
#import <objc/NSObject.h>
#if __has_include("DateInterop.h")
#import "DateInterop.h"
#else
@interface NSFormatter : NSObject
@end
#endif

@class NSString, NSLocale;
@interface NSUnit : NSObject
@end
@interface NSDimension : NSUnit
@end
@interface NSUnitDuration : NSDimension
@property (class, readonly, copy, nonnull) NSUnitDuration *milliseconds;
@end
@interface NSMeasurement : NSObject
- (nonnull instancetype)initWithDoubleValue:(double)value unit:(NSUnit * _Nonnull)unit;
@end
@interface NSMeasurementFormatter : NSFormatter
- (nonnull instancetype)init;
@property unsigned long unitOptions;
@property (copy, nonnull) NSLocale *locale;
- (NSString * _Nullable)stringFromMeasurement:(NSMeasurement * _Nonnull)measurement;
@end

// Keep NSString opaque so the overlay can coexist with #862's imported class.
@protocol TirolMeasurementText
- (const char * _Nullable)UTF8String;
- (unsigned long)lengthOfBytesUsingEncoding:(unsigned long)encoding;
@end

static inline NSObject * _Nullable TirolFormatMeasurement(NSMeasurementFormatter * _Nonnull formatter,
                                                          NSMeasurement * _Nonnull measurement) {
    return (NSObject *)[formatter stringFromMeasurement:measurement];
}

static inline const void * _Nullable TirolMeasurementBytes(NSObject * _Nonnull text,
                                                           unsigned long * _Nonnull length) {
    id<TirolMeasurementText> string = (id<TirolMeasurementText>)text;
    *length = [string lengthOfBytesUsingEncoding:4]; // NSUTF8StringEncoding
    return [string UTF8String];
}
