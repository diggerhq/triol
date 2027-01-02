// SPDX-License-Identifier: Apache-2.0
@import TirolStringInterop;
@import TirolURLInterop;
@import TirolErrorInterop;
#pragma clang assume_nonnull begin
@interface NSNumber (TirolNumbers)
+ (NSNumber *)numberWithLongLong:(long long)value;
+ (NSNumber *)numberWithBool:(BOOL)value;
@property(readonly) const char *objCType;
@property(readonly, getter=longLongValue) long long int64Value;
@property(readonly, getter=unsignedLongLongValue) unsigned long long uint64Value;
@property(readonly) double doubleValue;
@end
@interface NSArray (TirolArray)
+ (instancetype)arrayWithObjects:(const id _Nonnull __unsafe_unretained * _Nullable)objects count:(unsigned long)n;
@end
@interface NSDictionary (TirolDictionary)
+ (instancetype)dictionaryWithObjects:(NSArray *)objects forKeys:(NSArray *)keys;
- (NSArray *)allKeys;
- (id)objectForKey:(id)key;
@end
@interface NSSet : NSObject
+ (instancetype)setWithArray:(NSArray *)objects;
- (NSArray *)allObjects;
@end
@interface NSUndoManager : NSObject
- (void)registerUndoWithTarget:(id)target handler:(void (^)(id))body;
- (void)setActionName:(NSString *)name;
@end

static inline NSNumber *TBInteger(long long n) { return [NSNumber numberWithLongLong:n]; }
static inline NSNumber *TBBoolean(_Bool n) { return [NSNumber numberWithBool:n]; }
static inline NSArray *TBArray(const void * _Nullable values, unsigned long count) {
    return [NSArray arrayWithObjects:(const id __unsafe_unretained *)values count:count];
}
static inline const void *TBItem(NSArray *a, unsigned long i) {
    return (__bridge const void *)[a objectAtIndex:i];
}
static inline NSSet *TBSet(NSArray *a) { return [NSSet setWithArray:a]; }
static inline NSArray *TBMembers(NSSet *s) { return [s allObjects]; }
static inline NSDictionary *TBDict(NSArray *keys, NSArray *values) {
    return [NSDictionary dictionaryWithObjects:values forKeys:keys];
}
static inline NSArray *TBKeys(NSDictionary *d) { return [d allKeys]; }
static inline const void * _Nullable TBValue(NSDictionary *d, const void *key) {
    return (__bridge const void *)[d objectForKey:(__bridge id)key];
}
static inline void TBUndo(NSUndoManager *manager, const void *target, void (^handler)(const void *)) {
    [manager registerUndoWithTarget:(__bridge id)target handler:^(id object) {
        handler((__bridge const void *)object);
    }];
}
static inline void TBName(NSUndoManager *manager, NSString *name) { [manager setActionName:name]; }
#pragma clang assume_nonnull end
