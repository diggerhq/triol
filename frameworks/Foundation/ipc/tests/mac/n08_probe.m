// N08 Mac reference probe. Build and run only on an authorized reference Mac; it links
// the Mac's own Foundation and is never compiled in CI. Original work, Apache-2.0.
//
//   n08_probe positive   prints the transcript graded against tests/expected/positive.txt
//   n08_probe negative   prints the two negative-control lines (see README)
//
// The XPC service is an anonymous listener in the same process, reached through its
// endpoint: it exercises NSXPCConnection's proxy, encoding and secure decoding without
// a bundled service. The guest run uses the same binary.
#import <Foundation/Foundation.h>

@interface Widget : NSObject <NSSecureCoding>
@property (copy) NSString *name;
@property (strong) NSNumber *size;
@end
@implementation Widget
+ (BOOL)supportsSecureCoding { return YES; }
- (instancetype)initWithCoder:(NSCoder *)c {
    if ((self = [super init])) {
        _name = [c decodeObjectOfClass:[NSString class] forKey:@"name"];
        _size = [c decodeObjectOfClass:[NSNumber class] forKey:@"size"];
    }
    return self;
}
- (void)encodeWithCoder:(NSCoder *)c {
    [c encodeObject:_name forKey:@"name"];
    [c encodeObject:_size forKey:@"size"];
}
@end

@interface Secret : NSObject <NSSecureCoding>
@property (strong) NSData *payload;
@end
@implementation Secret
+ (BOOL)supportsSecureCoding { return YES; }
- (instancetype)initWithCoder:(NSCoder *)c {
    if ((self = [super init])) _payload = [c decodeObjectOfClass:[NSData class] forKey:@"payload"];
    return self;
}
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_payload forKey:@"payload"]; }
@end

@protocol N08UpperProtocol
- (void)upperString:(NSString *)s withReply:(void (^)(NSString *))reply;
- (void)sum:(long long)a and:(long long)b withReply:(void (^)(long long))reply;
- (void)makeWidget:(NSString *)name withReply:(void (^)(Widget *))reply;
- (void)words:(NSString *)s withReply:(void (^)(NSArray *))reply;
- (void)secretFor:(NSString *)s withReply:(void (^)(NSString *))reply;
@end

@interface Service : NSObject <N08UpperProtocol, NSXPCListenerDelegate>
@end
@implementation Service
- (void)upperString:(NSString *)s withReply:(void (^)(NSString *))reply { reply(s.uppercaseString); }
- (void)sum:(long long)a and:(long long)b withReply:(void (^)(long long))reply { reply(a + b); }
- (void)makeWidget:(NSString *)name withReply:(void (^)(Widget *))reply {
    Widget *w = [Widget new];
    w.name = name;
    w.size = @3;
    reply(w);
}
- (void)words:(NSString *)s withReply:(void (^)(NSArray *))reply {
    NSMutableArray *out = [NSMutableArray array];
    for (NSString *w in [s componentsSeparatedByString:@" "]) {
        if ([w isEqual:@"Secret"]) {
            Secret *x = [Secret new];
            x.payload = [@"k3y" dataUsingEncoding:NSUTF8StringEncoding];
            [out addObject:x];
        } else {
            [out addObject:w];
        }
    }
    reply(out);
}
- (void)secretFor:(NSString *)s withReply:(void (^)(NSString *))reply {
    Secret *x = [Secret new];
    x.payload = [@"k3y" dataUsingEncoding:NSUTF8StringEncoding];
    reply((NSString *)x);   // deliberately violates the declared reply type
}
- (BOOL)listener:(NSXPCListener *)l shouldAcceptNewConnection:(NSXPCConnection *)c {
    NSXPCInterface *i = [NSXPCInterface interfaceWithProtocol:@protocol(N08UpperProtocol)];
    c.exportedInterface = i;
    c.exportedObject = self;
    [c resume];
    return YES;
}
@end

// Same format as tfi_val_describe (see README "Transcript format").
static NSString *describe(id v) {
    if (!v) return @"nil";
    if ([v isKindOfClass:[NSString class]]) {
        NSMutableString *m = [v mutableCopy];
        [m replaceOccurrencesOfString:@"\\" withString:@"\\\\" options:0 range:NSMakeRange(0, m.length)];
        [m replaceOccurrencesOfString:@"\"" withString:@"\\\"" options:0 range:NSMakeRange(0, m.length)];
        return [NSString stringWithFormat:@"@\"%@\"", m];
    }
    if ([v isKindOfClass:[NSNumber class]]) return [NSString stringWithFormat:@"@(%@)", v];
    if ([v isKindOfClass:[NSData class]]) {
        NSMutableString *m = [NSMutableString stringWithString:@"<"];
        const uint8_t *b = [v bytes];
        for (NSUInteger i = 0; i < [v length]; i++) [m appendFormat:@"%02x", b[i]];
        [m appendString:@">"];
        return m;
    }
    if ([v isKindOfClass:[NSArray class]]) {
        NSMutableArray *parts = [NSMutableArray array];
        for (id x in v) [parts addObject:describe(x)];
        return [NSString stringWithFormat:@"[%@]", [parts componentsJoinedByString:@", "]];
    }
    if ([v isKindOfClass:[Widget class]])
        return [NSString stringWithFormat:@"<Widget name=%@ size=%@>", describe([v name]), describe([v size])];
    if ([v isKindOfClass:[Secret class]])
        return [NSString stringWithFormat:@"<Secret payload=%@>", describe([v payload])];
    return [v description];
}

static NSString *runChild(NSArray *args, NSString *input, NSTask **outTask) {
    NSTask *t = [NSTask new];
    t.executableURL = [NSURL fileURLWithPath:args[0]];
    t.arguments = [args subarrayWithRange:NSMakeRange(1, args.count - 1)];
    NSPipe *o = [NSPipe pipe], *i = [NSPipe pipe];
    t.standardOutput = o;
    t.standardInput = i;
    NSError *e = nil;
    if (![t launchAndReturnError:&e]) return [NSString stringWithFormat:@"launch error %ld", (long)e.code];
    if (input) [i.fileHandleForWriting writeData:[input dataUsingEncoding:NSUTF8StringEncoding]];
    [i.fileHandleForWriting closeFile];
    NSData *d = [o.fileHandleForReading readDataToEndOfFile];
    [t waitUntilExit];
    *outTask = t;
    return [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding];
}

static NSString *waitReply(void (^call)(void (^done)(NSString *))) {
    dispatch_semaphore_t s = dispatch_semaphore_create(0);
    __block NSString *out = @"timeout";
    call(^(NSString *r) { out = r; dispatch_semaphore_signal(s); });
    dispatch_semaphore_wait(s, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
    return out;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        BOOL negative = argc > 1 && !strcmp(argv[1], "negative");
        Service *svc = [Service new];
        NSXPCListener *l = [NSXPCListener anonymousListener];
        l.delegate = svc;
        [l resume];
        NSXPCConnection *c = [[NSXPCConnection alloc] initWithListenerEndpoint:l.endpoint];
        NSXPCInterface *ri = [NSXPCInterface interfaceWithProtocol:@protocol(N08UpperProtocol)];
        c.remoteObjectInterface = ri;
        [c resume];
        void (^onErr)(NSError *) = nil;
        if (!negative) {
            NSTask *t = nil;
            NSString *out = runChild(@[ @"/bin/cat" ], @"hello from the parent\n", &t);
            printf("child stdout: %s", out.UTF8String);
            printf("child status: %d reason: %ld\n", t.terminationStatus, (long)t.terminationReason);
            runChild(@[ @"/bin/sh", @"-c", @"exit 37" ], nil, &t);
            printf("exit child status: %d reason: %ld\n", t.terminationStatus, (long)t.terminationReason);
            id<N08UpperProtocol> sync = [c synchronousRemoteObjectProxyWithErrorHandler:^(NSError *e) {}];
            __block NSString *r = nil;
            [sync upperString:@"hello xpc" withReply:^(NSString *s) { r = describe(s); }];
            printf("upperString: %s\n", r.UTF8String);
            __block long long sum = 0;
            [sync sum:40 and:2 withReply:^(long long v) { sum = v; }];
            printf("sum: %lld\n", sum);
            r = waitReply(^(void (^done)(NSString *)) {
                id<N08UpperProtocol> p = [c remoteObjectProxyWithErrorHandler:^(NSError *e) {
                    done([NSString stringWithFormat:@"error %ld", (long)e.code]); }];
                [p makeWidget:@"gear" withReply:^(Widget *w) { done(describe(w)); }];
            });
            printf("makeWidget: %s\n", r.UTF8String);
            r = waitReply(^(void (^done)(NSString *)) {
                id<N08UpperProtocol> p = [c remoteObjectProxyWithErrorHandler:^(NSError *e) {
                    done([NSString stringWithFormat:@"error %ld", (long)e.code]); }];
                [p words:@"alpha beta" withReply:^(NSArray *a) { done(describe(a)); }];
            });
            printf("words: %s\n", r.UTF8String);
        } else {
            NSString *r = waitReply(^(void (^done)(NSString *)) {
                id<N08UpperProtocol> p = [c remoteObjectProxyWithErrorHandler:^(NSError *e) {
                    done([NSString stringWithFormat:@"error %ld", (long)e.code]); }];
                [p secretFor:@"k" withReply:^(NSString *s) { done(describe(s)); }];
            });
            printf("secretFor reply: %s\n", r.UTF8String);
            r = waitReply(^(void (^done)(NSString *)) {
                id<N08UpperProtocol> p = [c remoteObjectProxyWithErrorHandler:^(NSError *e) {
                    done([NSString stringWithFormat:@"error %ld", (long)e.code]); }];
                [p words:@"a Secret" withReply:^(NSArray *a) { done(describe(a)); }];
            });
            printf("words with Secret reply: %s\n", r.UTF8String);
        }
        (void)onErr;
        [c invalidate];
    }
    return 0;
}
