// SPDX-License-Identifier: Apache-2.0
#import "../Private.h"
extern int puts(const char *);

// All instances compare equal. Change only the lookup key's hash in the mutant.
@interface TestKey : NSObject { @public NSUInteger code; }
@end
@implementation TestKey
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[TestKey class]]; }
- (NSUInteger)hash { return code; }
- (id)copyWithZone:(void *)zone { return [self retain]; }
@end

int control(char mode) {
    if (mode == 'c') {
        NSString *s = [NSString stringWithUTF8String:"x\xf0\x9f\x8c\x8d"];
        char buf[6] = {0};
        if ([s _fastCStringContents:1] || [s _fastCharacterContents][2] != 0xdf0d ||
            ![s _encodingCantBeStoredInEightBitCFString] ||
            [s _fastestEncodingInCFStringEncoding] != 0x100 ||
            [s _getCString:buf maxLength:5 encoding:0x08000100] || buf[0] ||
            [s _getCString:buf maxLength:6 encoding:0x600] ||
            ![s _getCString:buf maxLength:6 encoding:0x08000100] ||
            memcmp(buf, [s UTF8String], 6)) return 5;
        NSString *ascii = [NSString stringWithUTF8String:"abc"];
        if ([ascii _smallestEncodingInCFStringEncoding] != 0x600 ||
            memcmp([ascii _fastCStringContents:1], "abc", 4)) return 6;
        puts("CF selector views ok");
        return 0;
    }
    if (mode == 'r') [[NSException exceptionWithName:[NSString stringWithUTF8String:"X"]
                                              reason:0 userInfo:0] raise];
    if (mode == 'a') [[NSArray array] objectAtIndex:0];
    if (mode == 'i') [NSIndexSet indexSetWithIndexesInRange:(NSRange){~0UL,2}];
    if (mode != 'g' && mode != 'b') return 2;
    TestKey *first = [[TestKey new] autorelease];
    TestKey *other = [[TestKey new] autorelease];
    other->code = mode == 'b';
    if (first == other || ![first isEqual:other]) return 3;
    NSNumber *value = [NSNumber numberWithInt:42];
    id keys[] = {first}, values[] = {value};
    NSDictionary *map = [NSDictionary dictionaryWithObjects:values forKeys:keys count:1];
    if ([map objectForKey:first] != value) return 4;
    if ([map objectForKey:other] != value) {
        puts("equal key missed");
        return 42;
    }
    puts("equal key found");
    return 0;
}
