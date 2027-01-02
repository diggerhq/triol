/*
 * Tirol L15 stub: declarations-only stand-in for Foundation (owned by N01),
 * written from the public Objective-C interface the Swift runtime sources
 * reference. No Apple SDK header was consulted or copied. It exists only so
 * the Swift runtime's ObjC-interop sources compile; it declares nothing the
 * runtime does not use and defines no behaviour. Replace with N01's headers.
 */
#ifndef TIROL_STUB_FOUNDATION_H
#define TIROL_STUB_FOUNDATION_H

#include <CoreFoundation/CoreFoundation.h>
#include <objc/NSObject.h>
#include <objc/NSObjCRuntime.h>

#if defined(__OBJC__)
typedef struct _NSZone NSZone;

@class NSString, NSDictionary, NSArray, NSCoder, NSBundle;

@protocol NSCopying
- (id)copyWithZone:(NSZone *)zone;
@end

@protocol NSMutableCopying
- (id)mutableCopyWithZone:(NSZone *)zone;
@end

@protocol NSCoding
- (instancetype)initWithCoder:(NSCoder *)coder;
@end

@interface NSObject (TirolStubNSObject)
- (NSString *)description;
- (NSString *)debugDescription;
- (id)copy;
- (id)mutableCopy;
@end

@interface NSCoder : NSObject
@end

@interface NSString : NSObject <NSCopying, NSMutableCopying>
@property (readonly) NSUInteger length;
- (const char *)UTF8String;
@property (readonly, copy) NSString *decomposedStringWithCanonicalMapping;
@end

@interface NSArray : NSObject <NSCopying, NSMutableCopying>
@property (readonly) NSUInteger count;
@end

@interface NSMutableArray : NSArray
@end

@interface NSDictionary : NSObject <NSCopying, NSMutableCopying>
@property (readonly) NSUInteger count;
@end

@interface NSSet : NSObject <NSCopying, NSMutableCopying>
@property (readonly) NSUInteger count;
@end

@interface NSEnumerator : NSObject
@end

@interface NSNull : NSObject <NSCopying>
+ (NSNull *)null;
@end

typedef NSString *NSErrorDomain;

@interface NSError : NSObject <NSCopying>
+ (instancetype)errorWithDomain:(NSErrorDomain)domain code:(NSInteger)code
                       userInfo:(NSDictionary *)dict;
@property (readonly, copy) NSErrorDomain domain;
@property (readonly) NSInteger code;
@property (readonly, copy) NSDictionary *userInfo;
@end

@interface NSBundle : NSObject
+ (NSBundle *)bundleForClass:(Class)aClass;
@end

typedef struct {
  NSInteger majorVersion;
  NSInteger minorVersion;
  NSInteger patchVersion;
} NSOperatingSystemVersion;
#endif /* __OBJC__ */

#endif /* TIROL_STUB_FOUNDATION_H */
