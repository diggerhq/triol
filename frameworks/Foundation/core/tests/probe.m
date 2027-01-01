// SPDX-License-Identifier: Apache-2.0
#ifdef REFERENCE
#import <Foundation/Foundation.h>
#else
#import "../Foundation.h"
#endif
extern int puts(const char *);
extern int strcmp(const char *, const char *);
#define CHECK(x) do { if (!(x)) { puts(#x); return 1; } } while (0)
#define STR(x) [NSString stringWithUTF8String:x]

int probe(void) {
    NSString *s = STR("x\xF0\x9F\x8C\x8D");
    NSMutableString *key = [[NSMutableString alloc] initWithString:s];
    unichar pair[2];
    [s getCharacters:pair range:(NSRange){1,2}];
    CHECK([s length] == 3 && pair[0] == 0xd83c && pair[1] == 0xdf0d);
    CHECK([s respondsToSelector:@selector(length)] && [key isKindOfClass:[NSString class]]);
    CHECK([key isEqual:s] && [key hash] == [s hash]);
    CHECK(!STR("\xed\xa0\x80") && !STR("\xf0\x80\x80\x80") && !STR("\xe2"));
    NSNumber *n = [NSNumber numberWithInteger:-7];
    CHECK([n boolValue] && [n intValue] == -7 && [n isEqual:[NSNumber numberWithInt:-7]]);
    CHECK([[NSValue valueWithPointer:pair] pointerValue] == pair);
    NSMutableDictionary *d = [NSMutableDictionary dictionary];
    [d setObject:n forKey:key];
    [key appendString:key];
    CHECK([key length] == 6 && [d objectForKey:s] == n && ![d objectForKey:key]);
    [d setObject:key forKey:s];
    CHECK([d count] == 1 && [d objectForKey:s] == key);
    [d removeObjectForKey:s];
    CHECK(![d count]);
    [d setObject:s forKey:NSLocalizedDescriptionKey];
    NSError *error = [NSError errorWithDomain:key code:-7 userInfo:d];
    CHECK([[error userInfo] isEqual:d]);
    [d removeObjectForKey:NSLocalizedDescriptionKey];
    CHECK([error code] == -7 && [[error domain] isEqual:key]);
    CHECK([[error localizedDescription] isEqual:s] && [[error userInfo] count] == 1);
    NSException *ex = [NSException exceptionWithName:key reason:s userInfo:d];
    CHECK([[ex name] isEqual:key] && [[ex reason] isEqual:s]);
    id objects[] = {n, s, n};
    NSArray *a = [NSArray arrayWithObjects:objects count:3];
    NSMutableArray *m = [NSMutableArray array];
    [m addObject:key];
    [m addObject:s];
    NSArray *snapshot = [m copy];
    CHECK([m isEqual:snapshot] && [m hash] == [snapshot hash]);
    [m removeObjectAtIndex:0];
    CHECK(![m isEqual:snapshot] && [snapshot count] == 2);
    [snapshot release];
    CHECK([m objectAtIndex:0] == s && [a count] == 3);
    CHECK([[NSSet setWithArray:a] count] == 2);
    NSMutableSet *set = [NSMutableSet set];
    [set addObject:s];
    [set addObject:STR([s UTF8String])];
    CHECK([set count] == 1 && [set containsObject:s]);
    CHECK([set isEqual:[NSSet setWithArray:m]]);
    [set removeObject:s];
    CHECK(![set count]);
    unsigned char bytes[16] = {0xab, 0xcd};
    NSData *data = [NSData dataWithBytes:bytes length:16];
    NSUUID *uuid = [[NSUUID alloc] initWithUUIDBytes:bytes];
    bytes[0] = 0;
    CHECK([data length] == 16 && ((const unsigned char *)[data bytes])[0] == 0xab);
    CHECK(!strcmp([[uuid UUIDString] UTF8String], "ABCD0000-0000-0000-0000-000000000000"));
    [uuid getUUIDBytes:bytes];
    CHECK(bytes[0] == 0xab);
    [uuid release];
    [key release];
    NSDate *date = [NSDate dateWithTimeIntervalSinceReferenceDate:1.5];
    CHECK([date timeIntervalSince1970] == 978307201.5);
    NSIndexSet *indexes = [NSIndexSet indexSetWithIndexesInRange:(NSRange){2,3}];
    CHECK([indexes count] == 3 && [indexes containsIndex:4] && ![indexes containsIndex:5]);
    NSCharacterSet *chars = [NSCharacterSet characterSetWithCharactersInString:s];
    CHECK([chars characterIsMember:'x'] && ![chars characterIsMember:'y']);
    puts("values and collections ok");
    return 0;
}
#ifdef REFERENCE
int main(void) { @autoreleasepool { return probe(); } }
#endif
