/* Selector declarations for CF dispatch sites. Tirol-original (R03), Apache-2.0.
 *
 * Covers the sites reached by probe/cf_probe.c (CFString, CFArray,
 * CFDictionary, CFNumber, CFDate basics). The remaining upstream dispatch
 * sites (170 in the pinned source) are child ticket R03-2; with
 * -Werror=objc-method-access they fail to build until declared here.
 * Types follow the public Foundation API; the underscore selectors are the
 * names at the upstream sites.
 */
#ifndef TIROL_CF_BRIDGE_SELECTORS_H
#define TIROL_CF_BRIDGE_SELECTORS_H

typedef unsigned long NSUInteger;
typedef unsigned short unichar;
typedef struct _NSRange { NSUInteger location; NSUInteger length; } NSRange;
static __inline__ __attribute__((always_inline)) NSRange NSMakeRange(NSUInteger loc, NSUInteger len) {
    NSRange r; r.location = loc; r.length = len; return r;
}

__attribute__((objc_root_class))
@interface NSObject
+ (Class)class;
- (Boolean)isKindOfClass:(Class)cls;
@end

@interface NSObject (TirolCFStringSites)
- (NSUInteger)length;
- (unichar)characterAtIndex:(NSUInteger)idx;
- (void)getCharacters:(unichar *)buffer range:(NSRange)range;
- (const char *)_fastCStringContents:(Boolean)nullTerminated;
- (const unichar *)_fastCharacterContents;
- (Boolean)_getCString:(char *)buffer maxLength:(NSUInteger)max encoding:(CFStringEncoding)enc;
- (Boolean)_encodingCantBeStoredInEightBitCFString;
- (CFStringEncoding)_smallestEncodingInCFStringEncoding;
- (CFStringEncoding)_fastestEncodingInCFStringEncoding;
@end

@interface NSObject (TirolCFCollectionSites)
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)idx;
- (id)objectForKey:(id)key;
@end

@interface NSObject (TirolCFDateSites)
- (CFTimeInterval)timeIntervalSinceReferenceDate;
@end

@class NSString, NSMutableString, NSArray, NSMutableArray, NSDictionary, NSMutableDictionary,
       NSSet, NSMutableSet, NSData, NSMutableData, NSNumber, NSDate, NSTimer, NSURL, NSError,
       NSCalendar, NSLocale, NSTimeZone, NSCharacterSet, NSMutableCharacterSet,
       NSAttributedString, NSMutableAttributedString, NSInputStream, NSOutputStream;

#endif
