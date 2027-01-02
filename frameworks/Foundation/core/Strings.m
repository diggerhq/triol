// SPDX-License-Identifier: Apache-2.0
#import "Private.h"

// Keep both views so indices are UTF-16 offsets, even for supplementary scalars.
static BOOL decode(const unsigned char *s, unichar *out, NSUInteger *length) {
    NSUInteger n = 0;
    while (*s) {
        unsigned c = *s++, extra;
        if (c < 128) extra = 0;
        else if (c >= 0xc2 && c <= 0xdf) { extra = 1; c &= 31; }
        else if (c >= 0xe0 && c <= 0xef) { extra = 2; c &= 15; }
        else if (c >= 0xf0 && c <= 0xf4) { extra = 3; c &= 7; }
        else return 0;
        for (unsigned i = 0; i < extra; i++) {
            if ((*s & 0xc0) != 0x80) return 0;
            c = (c << 6) | (*s++ & 63);
        }
        if ((extra == 2 && c < 2048) || (extra == 3 && c < 65536) ||
            (c >= 0xd800 && c <= 0xdfff) || c > 0x10ffff) return 0;
        if (c >= 65536) {
            c -= 65536;
            out[n++] = 0xd800 + (c >> 10);
            c = 0xdc00 + (c & 1023);
        }
        out[n++] = c;
    }
    *length = n;
    return 1;
}

@implementation NSString
+ (instancetype)stringWithUTF8String:(const char *)s {
    return [[[self alloc] initWithUTF8String:s] autorelease];
}
- (instancetype)init { return [self initWithUTF8String:""]; }
- (instancetype)initWithString:(NSString *)s {
    return [self initWithUTF8String:[s UTF8String]];
}
- (instancetype)initWithUTF8String:(const char *)s {
    if (!(self = [super init])) return 0;
    if (!s) tirol_foundation_unsupported("ns_null_string");
    NSUInteger n = strlen(s);
    _units = resize(0, n + 1, sizeof(unichar));
    if (!decode((const unsigned char *)s, _units, &_length)) {
        [self release];
        return 0;
    }
    _utf8 = memcpy(resize(0, n + 1, 1), s, n + 1);
    return self;
}
- (NSString *)description { return self; }
- (id)copyWithZone:(void *)zone { return [[NSString alloc] initWithString:self]; }
- (NSUInteger)length { return _length; }
- (const char *)UTF8String { return _utf8; }
- (unichar)characterAtIndex:(NSUInteger)i {
    if (i >= _length) tirol_foundation_unsupported("ns_string_range");
    return _units[i];
}
- (void)getCharacters:(unichar *)out range:(NSRange)r {
    if (r.location > _length || r.length > _length - r.location)
        tirol_foundation_unsupported("ns_string_range");
    if (r.length) memcpy(out, _units + r.location, r.length * sizeof(unichar));
}
- (BOOL)isEqualToString:(NSString *)s {
    if (!s || _length != [s length]) return 0;
    for (NSUInteger i = 0; i < _length; i++)
        if (_units[i] != [s characterAtIndex:i]) return 0;
    return 1;
}
- (BOOL)isEqual:(id)o {
    return [o isKindOfClass:[NSString class]] && [self isEqualToString:o];
}
- (NSUInteger)hash {
    NSUInteger h = 0;
    for (NSUInteger i = 0; i < _length; i++) h = h * 31 + _units[i];
    return h;
}
- (void)dealloc { free(_utf8); free(_units); [super dealloc]; }
@end

@implementation NSMutableString
- (void)appendString:(NSString *)s {
    if (!s) tirol_foundation_unsupported("ns_null_string");
    // Read both inputs before releasing either view (including self-append).
    NSUInteger a = strlen(_utf8), b = strlen([s UTF8String]);
    if (b >= 0x7fffffffUL - a) tirol_foundation_unsupported("ns_size");
    char *joined = resize(0, a + b + 1, 1);
    memcpy(joined, _utf8, a);
    memcpy(joined + a, [s UTF8String], b + 1);
    _units = resize(_units, a + b + 1, sizeof(unichar));
    if (!decode((const unsigned char *)joined, _units, &_length))
        tirol_foundation_unsupported("ns_encoding");
    free(_utf8);
    _utf8 = joined;
}
@end

// CF can borrow either buffer until mutation. Never present multibyte UTF-8
// as one byte per UTF-16 code unit.
@implementation NSString (TirolCF)
- (const char *)_fastCStringContents:(unsigned char)terminated {
    return strlen(_utf8) == _length ? _utf8 : 0;
}
- (const unichar *)_fastCharacterContents { return _units; }
- (unsigned char)_getCString:(char *)out maxLength:(NSUInteger)max encoding:(unsigned)enc {
    if (enc == 0x600) {
        if (![self _fastCStringContents:1]) return 0;
    } else if (enc != 0x08000100) {
        tirol_foundation_unsupported("ns_cf_encoding");
    }
    NSUInteger n = strlen(_utf8);
    if (n >= max) return 0;
    memcpy(out, _utf8, n + 1);
    return 1;
}
- (unsigned char)_encodingCantBeStoredInEightBitCFString {
    // A non-BMP scalar cannot fit any single-byte encoding. Otherwise let
    // CF try conversion, since the system eight-bit encoding varies.
    for (NSUInteger i = 0; i < _length; i++)
        if (_units[i] >= 0xd800 && _units[i] <= 0xdbff) return 1;
    return 0;
}
- (unsigned)_smallestEncodingInCFStringEncoding {
    return [self _fastCStringContents:1] ? 0x600 : 0x100;
}
- (unsigned)_fastestEncodingInCFStringEncoding { return 0x100; }
@end
