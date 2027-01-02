// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (nullable instancetype)initWithBytes:(const void *)bytes length:(unsigned long)length encoding:(unsigned long)encoding;
- (const char * _Nullable)UTF8String;
- (unsigned long)lengthOfBytesUsingEncoding:(unsigned long)encoding;
@end
typedef NSString *NSURLResourceKey __attribute__((swift_wrapper(struct)));
@interface NSNumber : NSObject
- (BOOL)boolValue;
@end
@class NSError;
@interface NSURL : NSObject
+ (nullable instancetype)URLWithString:(NSString *)string;
+ (nullable instancetype)fileURLWithPath:(NSString *)path relativeToURL:(nullable NSURL *)base;
+ (nullable instancetype)fileURLWithPath:(NSString *)path isDirectory:(BOOL)dir relativeToURL:(nullable NSURL *)base;
@property(readonly) NSString *absoluteString;
@property(readonly) NSURL *absoluteURL;
@property(readonly, nullable) NSString *path, *pathExtension, *lastPathComponent, *scheme, *host, *query, *fragment;
- (BOOL)isFileURL;
- (BOOL)hasDirectoryPath;
- (nullable NSURL *)URLByAppendingPathComponent:(NSString *)component;
- (nullable NSURL *)URLByDeletingLastPathComponent;
- (nullable NSURL *)URLByDeletingPathExtension;
- (nullable NSURL *)URLByStandardizingPath;
- (nullable NSURL *)URLByResolvingSymlinksInPath;
- (BOOL)getResourceValue:(id _Nullable * _Nonnull)value forKey:(NSString *)key error:(NSError * _Nullable * _Nullable)error;
@end
@interface NSURLComponents : NSObject
+ (nullable instancetype)componentsWithString:(NSString *)text;
+ (nullable instancetype)componentsWithURL:(NSURL *)url resolvingAgainstBaseURL:(BOOL)resolve;
@property(readonly, nullable) NSString *path, *percentEncodedPath;
@end

// Normalize BOOL on Darwin and avoid the importer's URL-to-NSURL bridging.
static inline const void *_Nullable TURLBytes(NSString *text) { return [text UTF8String]; }
static inline _Bool TURLSame(NSObject *a, NSObject *b) { return [a isEqual:b]; }
static inline NSURL *_Nullable TURLParse(NSString *text) { return [NSURLComponents componentsWithString:text] ? [NSURL URLWithString:text] : (NSURL *)0; }
static inline NSURL *_Nullable TURLFile(NSString *path, int hint, NSURL *_Nullable base) {
    if (hint < 0) return [NSURL fileURLWithPath:path relativeToURL:base];
    return [NSURL fileURLWithPath:path isDirectory:hint != 0 relativeToURL:base];
}
static inline NSURL *TURLAbsolute(NSURL *url) { return url.absoluteURL; }
static inline _Bool TURLIsFile(NSURL *url) { return [url isFileURL]; }
static inline _Bool TURLDirectory(NSURL *url) { return [url hasDirectoryPath]; }
static inline NSURL *_Nullable TURLAppend(NSURL *url, NSString *part) {
    return [url URLByAppendingPathComponent:part];
}
static inline NSURL *_Nullable TURLParent(NSURL *url) { return [url URLByDeletingLastPathComponent]; }
static inline NSURL *_Nullable TURLStem(NSURL *url) { return [url URLByDeletingPathExtension]; }
static inline NSURL *_Nullable TURLStandard(NSURL *url) { return [url URLByStandardizingPath]; }
static inline NSURL *_Nullable TURLResolve(NSURL *url) { return [url URLByResolvingSymlinksInPath]; }
static inline NSString *_Nullable TURLPath(NSURL *url, _Bool resolve, _Bool encoded) {
    NSURLComponents *parts = [NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:resolve];
    return encoded ? parts.percentEncodedPath : parts.path;
}
static inline _Bool TURLBool(NSNumber *number) { return [number boolValue]; }
static inline NSObject *_Nullable TURLRead(NSURL *url, NSString *key, _Bool *ok) {
    id result = (id)0;
    *ok = [url getResourceValue:&result forKey:key error:0];
    return result;
}
#pragma clang assume_nonnull end
