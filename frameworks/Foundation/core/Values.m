// SPDX-License-Identifier: Apache-2.0
#import "Private.h"

@implementation NSValue
+ (instancetype)valueWithPointer:(const void *)p {
    NSValue *v = [self new];
    v->_pointer = (void *)p;
    return [v autorelease];
}
- (void *)pointerValue { return _pointer; }
- (NSUInteger)hash { return (NSUInteger)_pointer; }
- (BOOL)isEqual:(id)o { return [o class] == [self class] && [o pointerValue] == _pointer; }
- (id)copyWithZone:(void *)zone { return [self retain]; }
@end
@implementation NSNumber
+ (instancetype)valueWithPointer:(const void *)p { tirol_foundation_unsupported("ns_number_pointer"); }
+ (instancetype)numberWithInteger:(NSInteger)n {
    NSNumber *v = [self new];
    v->_integer = n;
    return [v autorelease];
}
+ (instancetype)numberWithInt:(int)n { return [self numberWithInteger:n]; }
+ (instancetype)numberWithBool:(BOOL)n { return [self numberWithInteger:n]; }
- (NSInteger)integerValue { return _integer; }
- (int)intValue { return (int)_integer; }
- (BOOL)boolValue { return _integer != 0; }
- (NSUInteger)hash { return (NSUInteger)_integer; }
- (BOOL)isEqual:(id)o {
    return [o isKindOfClass:[NSNumber class]] && [o integerValue] == _integer;
}
- (void *)pointerValue { tirol_foundation_unsupported("ns_number_pointer"); }
@end

@implementation NSData
+ (instancetype)dataWithBytes:(const void *)bytes length:(NSUInteger)n {
    NSData *d = [self new];
    if (n && !bytes) tirol_foundation_unsupported("ns_data_null");
    if (n) d->_bytes = memcpy(resize(0, n, 1), bytes, n);
    d->_length = n;
    return [d autorelease];
}
- (const void *)bytes { return _bytes; }
- (NSUInteger)length { return _length; }
- (NSUInteger)hash { return _length; }
- (BOOL)isEqual:(id)o {
    return [o isKindOfClass:[NSData class]] && [o length] == _length &&
        (!_length || !memcmp(_bytes, [o bytes], _length));
}
- (id)copyWithZone:(void *)zone { return [self retain]; }
- (void)dealloc { free(_bytes); [super dealloc]; }
@end

@implementation NSDate
+ (instancetype)dateWithTimeIntervalSinceReferenceDate:(double)t {
    NSDate *d = [[self alloc] initWithTimeIntervalSinceReferenceDate:t];
    return [d autorelease];
}
- (instancetype)init { tirol_foundation_unsupported("ns_clock"); }
- (instancetype)initWithTimeIntervalSinceReferenceDate:(double)t {
    if ((self = [super init])) _seconds = t;
    return self;
}
- (double)timeIntervalSinceReferenceDate { return _seconds; }
- (double)timeIntervalSince1970 { return _seconds + 978307200.0; }
- (NSUInteger)hash {
    NSUInteger bits;
    memcpy(&bits, &_seconds, sizeof(bits));
    return _seconds == 0 ? 0 : bits;
}
- (BOOL)isEqual:(id)o {
    return o == self || ([o isKindOfClass:[NSDate class]] &&
        [o timeIntervalSinceReferenceDate] == _seconds);
}
- (id)copyWithZone:(void *)zone { return [self retain]; }
@end

@implementation NSError
+ (instancetype)errorWithDomain:(NSString *)domain code:(NSInteger)code userInfo:(NSDictionary *)info {
    if (!domain) tirol_foundation_unsupported("ns_error_domain");
    NSError *e = [self new];
    e->_domain = [domain copy];
    e->_code = code;
    e->_info = [info copy];
    return [e autorelease];
}
- (NSString *)domain { return _domain; }
- (NSInteger)code { return _code; }
- (NSDictionary *)userInfo { return _info; }
- (NSString *)localizedDescription {
    NSString *s = [_info objectForKey:NSLocalizedDescriptionKey];
    if (!s) tirol_foundation_unsupported("ns_localization");
    return s;
}
- (void)dealloc { [_domain release]; [_info release]; [super dealloc]; }
@end
@implementation NSException
+ (instancetype)exceptionWithName:(NSString *)name reason:(NSString *)reason userInfo:(NSDictionary *)info {
    if (!name) tirol_foundation_unsupported("ns_exception_name");
    NSException *e = [self new];
    e->_name = [name copy];
    e->_reason = [reason copy];
    e->_info = [info retain];
    return [e autorelease];
}
- (NSString *)name { return _name; }
- (NSString *)reason { return _reason; }
- (NSDictionary *)userInfo { return _info; }
- (void)raise { tirol_foundation_unsupported("ns_raise"); }
- (void)dealloc { [_name release]; [_reason release]; [_info release]; [super dealloc]; }
@end
@implementation NSIndexSet
+ (instancetype)indexSetWithIndexesInRange:(NSRange)r {
    if (r.location > __LONG_MAX__ || r.length > __LONG_MAX__ - r.location)
        tirol_foundation_unsupported("ns_index_range");
    NSIndexSet *s = [self new];
    s->_range = r;
    return [s autorelease];
}
- (NSUInteger)count { return _range.length; }
- (BOOL)containsIndex:(NSUInteger)i {
    return i >= _range.location && i - _range.location < _range.length;
}
@end
@implementation NSCharacterSet
+ (instancetype)characterSetWithCharactersInString:(NSString *)s {
    NSCharacterSet *set = [self new];
    set->_members = [s copy];
    return [set autorelease];
}
- (BOOL)characterIsMember:(unichar)c {
    for (NSUInteger i = 0; i < [_members length]; i++)
        if ([_members characterAtIndex:i] == c) return 1;
    return 0;
}
- (void)dealloc { [_members release]; [super dealloc]; }
@end
@implementation NSUUID
- (instancetype)init { tirol_foundation_unsupported("ns_random_uuid"); }
- (instancetype)initWithUUIDBytes:(const unsigned char *)bytes {
    if ((self = [super init])) memcpy(_uuid, bytes, 16);
    return self;
}
- (void)getUUIDBytes:(unsigned char *)out { memcpy(out, _uuid, 16); }
- (NSString *)UUIDString {
    const char *hex = "0123456789ABCDEF";
    char s[37];
    unsigned n = 0;
    for (unsigned i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10) s[n++] = '-';
        s[n++] = hex[_uuid[i] >> 4];
        s[n++] = hex[_uuid[i] & 15];
    }
    s[n] = 0;
    return [NSString stringWithUTF8String:s];
}
- (NSUInteger)hash {
    NSUInteger h = 0;
    for (unsigned i = 0; i < 16; i++) h = h * 31 + _uuid[i];
    return h;
}
- (BOOL)isEqual:(id)o {
    if (![o isKindOfClass:[NSUUID class]]) return 0;
    unsigned char other[16];
    [o getUUIDBytes:other];
    return !memcmp(_uuid, other, 16);
}
- (id)copyWithZone:(void *)zone { return [self retain]; }
@end
