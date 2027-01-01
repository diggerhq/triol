// SPDX-License-Identifier: Apache-2.0
#import "Private.h"

@implementation NSArray
+ (instancetype)array { return [[self new] autorelease]; }
+ (instancetype)arrayWithObjects:(const id *)objects count:(NSUInteger)n {
    NSArray *a = [self array];
    if (n) a->_items = resize(0, n, sizeof(id));
    for (NSUInteger i = 0; i < n; i++) {
        if (!objects[i]) tirol_foundation_unsupported("ns_nil_item");
        a->_items[i] = [objects[i] retain];
    }
    a->_count = n;
    return a;
}
- (NSUInteger)count { return _count; }
- (id)objectAtIndex:(NSUInteger)i {
    if (i >= _count) tirol_foundation_unsupported("ns_array_range");
    return _items[i];
}
- (id)objectAtIndexedSubscript:(NSUInteger)i { return [self objectAtIndex:i]; }
- (id)copyWithZone:(void *)zone {
    return [[NSArray arrayWithObjects:_items count:_count] retain];
}
- (NSUInteger)hash { return _count; }
- (BOOL)isEqual:(id)o {
    if (self == o) return 1;
    if (![o isKindOfClass:[NSArray class]] || [o count] != _count) return 0;
    for (NSUInteger i = 0; i < _count; i++)
        if (![_items[i] isEqual:[o objectAtIndex:i]]) return 0;
    return 1;
}
- (void)dealloc {
    while (_count) [_items[--_count] release];
    free(_items);
    [super dealloc];
}
@end
@implementation NSMutableArray
- (void)addObject:(id)o {
    if (!o) tirol_foundation_unsupported("ns_nil_item");
    _items = resize(_items, _count + 1, sizeof(id));
    _items[_count++] = [o retain];
}
- (void)removeObjectAtIndex:(NSUInteger)i {
    id old = [self objectAtIndex:i];
    --_count;
    memmove(_items + i, _items + i + 1, (_count - i) * sizeof(id));
    [old release];
}
@end

// Small maps scan cached hashes before messaging keys. Equal keys must hash alike.
struct Entry { NSUInteger hash; id key, value; };
@implementation NSDictionary
+ (instancetype)dictionary { return [[self new] autorelease]; }
+ (instancetype)dictionaryWithObjects:(const id *)values forKeys:(const id *)keys count:(NSUInteger)n {
    NSDictionary *d = [self dictionary];
    for (NSUInteger i = 0; i < n; i++) [d insert:values[i] key:keys[i]];
    return d;
}
- (NSUInteger)count { return _count; }
- (NSUInteger)find:(id)key {
    NSUInteger h = [key hash];
    for (NSUInteger i = 0; i < _count; i++)
        if (_entries[i].hash == h && [_entries[i].key isEqual:key]) return i;
    return _count;
}
- (id)objectForKey:(id)key {
    NSUInteger i = [self find:key];
    return i == _count ? 0 : _entries[i].value;
}
- (id)objectForKeyedSubscript:(id)key { return [self objectForKey:key]; }
- (void)insert:(id)value key:(id)key {
    if (!key || !value) tirol_foundation_unsupported("ns_nil_item");
    NSUInteger i = [self find:key];
    if (i == _count) {
        id snapshot = [key copy];
        _entries = resize(_entries, _count + 1, sizeof(struct Entry));
        _entries[_count++] = (struct Entry){[snapshot hash], snapshot, [value retain]};
    } else {
        id old = _entries[i].value;
        _entries[i].value = [value retain];
        [old release];
    }
}
- (id)copyWithZone:(void *)zone {
    NSDictionary *d = [NSDictionary new];
    for (NSUInteger i = 0; i < _count; i++)
        [d insert:_entries[i].value key:_entries[i].key];
    return d;
}
- (NSUInteger)hash { return _count; }
- (BOOL)isEqual:(id)o {
    if (self == o) return 1;
    if (![o isKindOfClass:[NSDictionary class]] || [o count] != _count) return 0;
    for (NSUInteger i = 0; i < _count; i++)
        if (![_entries[i].value isEqual:[o objectForKey:_entries[i].key]]) return 0;
    return 1;
}
- (void)dealloc {
    while (_count) {
        struct Entry e = _entries[--_count];
        [e.key release];
        [e.value release];
    }
    free(_entries);
    [super dealloc];
}
@end
@implementation NSMutableDictionary
- (void)setObject:(id)value forKey:(id)key { [self insert:value key:key]; }
- (void)removeObjectForKey:(id)key {
    NSUInteger i = [self find:key];
    if (i == _count) return;
    struct Entry old = _entries[i];
    _entries[i] = _entries[--_count];
    [old.key release];
    [old.value release];
}
@end

@implementation NSSet
- (instancetype)init {
    if ((self = [super init])) _items = [NSMutableArray new];
    return self;
}
+ (instancetype)set { return [[self new] autorelease]; }
+ (instancetype)setWithArray:(NSArray *)items {
    NSSet *s = [self set];
    for (NSUInteger i = 0; i < [items count]; i++) {
        id o = [items objectAtIndex:i];
        if (![s containsObject:o]) [s->_items addObject:o];
    }
    return s;
}
- (NSUInteger)count { return [_items count]; }
- (NSUInteger)find:(id)o {
    for (NSUInteger i = 0; i < [_items count]; i++)
        if ([[_items objectAtIndex:i] isEqual:o]) return i;
    return [_items count];
}
- (BOOL)containsObject:(id)o { return [self find:o] != [_items count]; }
- (id)copyWithZone:(void *)zone { return [[NSSet setWithArray:_items] retain]; }
- (NSUInteger)hash { return [self count]; }
- (BOOL)isEqual:(id)o {
    if (self == o) return 1;
    if (![o isKindOfClass:[NSSet class]] || [o count] != [self count]) return 0;
    for (NSUInteger i = 0; i < [self count]; i++)
        if (![o containsObject:[_items objectAtIndex:i]]) return 0;
    return 1;
}
- (void)dealloc { [_items release]; [super dealloc]; }
@end
@implementation NSMutableSet
- (void)addObject:(id)o { if (![self containsObject:o]) [_items addObject:o]; }
- (void)removeObject:(id)o {
    NSUInteger i = [self find:o];
    if (i != [_items count]) [_items removeObjectAtIndex:i];
}
@end
