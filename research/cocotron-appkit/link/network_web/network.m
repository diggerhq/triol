// SPDX-License-Identifier: Apache-2.0
#ifdef __APPLE__
#import <objc/NSObject.h>
#else
#import <Foundation/NSObject.h>
#endif
#include "network.h"
#include <Block.h>
#include <netdb.h>
#include <stdlib.h>
#include <string.h>

#ifdef TIROL_NETWORK_CONNECTIONS
#include "ownership.inc"
#else
#define TirolProviderObject NSObject
#endif

// WebCore's dynamicOSObjectCast looks up this protocol by name.
@protocol OS_nw_endpoint
@end

@interface TirolEndpoint : TirolProviderObject <OS_nw_endpoint> {
@public
    char *host, *service, *trackerName;
    struct sockaddr_storage address;
}
@end
@implementation TirolEndpoint
- (void)dealloc {
    free(trackerName);
    free(host);
    free(service);
    [super dealloc];
}
@end

id nw_retain(id object) { return [object retain]; }
void nw_release(id object) { [object release]; }

id nw_endpoint_create_host(const char *host, const char *service) {
    if (!host || !*host || !service || !*service) return nil;
    TirolEndpoint *e = [TirolEndpoint new];
    if (!e) return nil;
    e->host = strdup(host);
    e->service = strdup(service);
    if (e->host && e->service) return e;
    [e release];
    return nil;
}

int nw_endpoint_get_type(id object) {
#ifdef TIROL_NETWORK_CONNECTIONS
    if (!ownsHandle(object, [TirolEndpoint class])) return 0;
#endif
    TirolEndpoint *e = object;
    return !e ? 0 : e->host ? 2 : 1;
}

const char *nw_endpoint_get_hostname(id object) {
#ifdef TIROL_NETWORK_CONNECTIONS
    if (!ownsHandle(object, [TirolEndpoint class])) return NULL;
#endif
    TirolEndpoint *e = object;
    return e ? e->host : NULL;
}

const char *nw_endpoint_get_known_tracker_name(id object) {
#ifdef TIROL_NETWORK_CONNECTIONS
    if (!ownsHandle(object, [TirolEndpoint class])) return NULL;
#endif
    TirolEndpoint *e = object;
    return e ? e->trackerName : NULL;
}

const struct sockaddr *nw_endpoint_get_address(id object) {
#ifdef TIROL_NETWORK_CONNECTIONS
    if (!ownsHandle(object, [TirolEndpoint class])) return NULL;
#endif
    TirolEndpoint *e = object;
    return e && !e->host ? (const struct sockaddr *)&e->address : NULL;
}

@interface TirolContext : NSObject {
@public
    char *label;
    NWTrackerLookup lookupTracker;
    int privacy;
}
@end
@implementation TirolContext
- (void)dealloc {
    if (lookupTracker) Block_release(lookupTracker);
    free(label);
    [super dealloc];
}
@end

id nw_context_create(const char *label) {
    if (!label) return nil;
    TirolContext *c = [TirolContext new];
    if (c && (c->label = strdup(label))) return c;
    [c release];
    return nil;
}

// Configure the context before creating paths, as for the privacy level.
void nw_context_set_tracker_lookup_callback(id context, NWTrackerLookup lookup) {
    TirolContext *c = context;
    if (!c) return;
    NWTrackerLookup old = c->lookupTracker;
    c->lookupTracker = lookup ? Block_copy(lookup) : NULL;
    if (old) Block_release(old);
}

void nw_context_set_privacy_level(id context, int level) {
    TirolContext *c = context;
    if (c) c->privacy = level;
}

@interface TirolParameters : TirolProviderObject {
@public
    TirolContext *context;
    NWToken token;
    char *bundle;
}
@end
@implementation TirolParameters
- (void)dealloc {
    [context release];
    free(bundle);
    [super dealloc];
}
@end

id nw_parameters_create(void) { return [TirolParameters new]; }
void nw_parameters_set_context(id parameters, id context) {
    TirolParameters *p = parameters;
    if (!p) return;
    [context retain];
    [p->context release];
    p->context = context;
}
void nw_parameters_set_source_application(id parameters, NWToken token) {
    TirolParameters *p = parameters;
    if (p) p->token = token;
}
void nw_parameters_set_source_application_by_bundle_id(id parameters, const char *bundle) {
    TirolParameters *p = parameters;
    if (!p) return;
    char *copy = bundle ? strdup(bundle) : NULL;
    free(p->bundle);
    p->bundle = copy;
}

// This evaluator has one immutable path. Snapshot the request before
// crossing queues. Source attribution is metadata, never authority.
@interface TirolPath : NSObject {
@public
    TirolEndpoint *endpoint;
    int privacy;
    NWToken token;
    char *bundle;
}
@end
@implementation TirolPath
- (void)dealloc {
    [endpoint release];
    free(bundle);
    [super dealloc];
}
@end

id nw_path_create_evaluator_for_endpoint(id endpoint, id parameters) {
    TirolParameters *p = parameters;
    if (!endpoint || !p) return nil;
    TirolPath *path = [TirolPath new];
    if (!path) return nil;
    // A direct path has no proxy rewrite. Copy the destination without
    // inheriting a verdict from a different session or mutating the input.
    TirolEndpoint *source = endpoint;
    TirolEndpoint *remote = source->host
        ? nw_endpoint_create_host(source->host, source->service) : [TirolEndpoint new];
    if (!remote) {
        [path release];
        return nil;
    }
    remote->address = source->address;
    path->endpoint = remote;
    path->privacy = p->context ? p->context->privacy : 0;
    path->token = p->token;
    if (p->bundle && !(path->bundle = strdup(p->bundle))) {
        [path release];
        return nil;
    }
    if (p->context && p->context->lookupTracker) {
        // ResourceError reads the name after a separate CFNetwork blocking
        // decision. Policy eligibility alone is neither a name nor a block.
        const char *name = NULL, *owner = NULL;
        bool canBlock = false;
        NWTrackerLookup lookup = Block_copy(p->context->lookupTracker);
        lookup(source, &name, &owner, &canBlock);
        bool named = name && *name;
        if (named) remote->trackerName = strdup(name);
        Block_release(lookup);
        if (named && !remote->trackerName) {
            [path release];
            return nil;
        }
    }
    return path;
}
id nw_path_evaluator_copy_path(id evaluator) { return [evaluator retain]; }

id nw_path_copy_effective_remote_endpoint(id path) {
    // NSError.userInfo is untyped. Never read ivars from a foreign path.
    if (![path isKindOfClass:[TirolPath class]]) return nil;
    return [((TirolPath *)path)->endpoint retain];
}

@interface TirolAddresses : NSObject {
@public
    size_t count;
    TirolEndpoint **items;
}
@end
@implementation TirolAddresses
- (void)dealloc {
    for (size_t i = 0; i < count; ++i) [items[i] release];
    free(items);
    [super dealloc];
}
@end
size_t nw_array_get_count(id array) {
    TirolAddresses *a = array;
    return a ? a->count : 0;
}
id nw_array_get_object_at_index(id array, size_t i) {
    TirolAddresses *a = array;
    return a && i < a->count ? a->items[i] : nil;
}

static id lookup(TirolPath *path) {
    // Never log names or source identities. No alternate DNS server or
    // fallback out of the system resolver, including for silent requests.
    TirolEndpoint *e = path->endpoint;
    if (!e->host || path->privacy < 0 || path->privacy > 4) return nil;
    struct addrinfo hints = { .ai_family = AF_UNSPEC, .ai_socktype = SOCK_STREAM };
    struct addrinfo *list = NULL;
    if (getaddrinfo(e->host, e->service, &hints, &list) || !list) return nil;
    size_t capacity = 0;
    for (struct addrinfo *i = list; i; i = i->ai_next) ++capacity;
    TirolAddresses *a = [TirolAddresses new];
    if (a && (a->items = calloc(capacity, sizeof(*a->items)))) {
        for (struct addrinfo *i = list; i; i = i->ai_next) {
            if (!i->ai_addr || (i->ai_family != AF_INET && i->ai_family != AF_INET6)
                || i->ai_addrlen > sizeof(struct sockaddr_storage)) continue;
            TirolEndpoint *item = [TirolEndpoint new];
            if (!item) break;
            memcpy(&item->address, i->ai_addr, i->ai_addrlen);
            a->items[a->count++] = item;
        }
    }
    freeaddrinfo(list);
    if (nw_array_get_count(a)) return a;
    [a release];
    return nil;
}

@interface TirolResolver : NSObject {
@public
    TirolPath *path;
    dispatch_queue_t queue;
    void *handler;
    TirolAddresses *results;
    bool started, cancelled;
}
@end
@implementation TirolResolver
- (void)dealloc {
    [path release];
    [results release];
    if (queue) dispatch_release(queue);
    if (handler) Block_release(handler);
    [super dealloc];
}
@end

id nw_resolver_create_with_path(id path) {
    if (!path) return nil;
    TirolResolver *r = [TirolResolver new];
    if (r) r->path = [path retain];
    return r;
}

// The queued job owns one retain across both hops. Delivery and cancel
// compete for the copied block. Once claimed, a callback may finish,
// including cancelling itself. Never invoke or destroy a block under lock.
static NWUpdate takeHandler(TirolResolver *r) {
    return __atomic_exchange_n(&r->handler, NULL, __ATOMIC_SEQ_CST);
}
static void deliver(void *opaque) {
    TirolResolver *r = opaque;
    NWUpdate update = takeHandler(r);
    if (update) {
        update(2, r->results);
        Block_release(update);
    }
    [r release];
}
static void resolve(void *opaque) {
    TirolResolver *r = opaque;
    if (!__atomic_load_n(&r->cancelled, __ATOMIC_SEQ_CST))
        r->results = lookup(r->path);
    dispatch_async_f(r->queue, r, deliver);
}
bool nw_resolver_set_update_handler(id resolver, dispatch_queue_t queue, NWUpdate update) {
    TirolResolver *r = resolver;
    if (!r || !queue || !update || __atomic_exchange_n(&r->started, true, __ATOMIC_SEQ_CST))
        return false;
    [r retain];
    dispatch_retain(queue);
    r->queue = queue;
    __atomic_store_n(&r->handler, Block_copy(update), __ATOMIC_SEQ_CST);
    if (__atomic_load_n(&r->cancelled, __ATOMIC_SEQ_CST)) {
        NWUpdate discarded = takeHandler(r);
        if (discarded) Block_release(discarded);
        [r release];
        return false;
    }
    dispatch_async_f(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0), r, resolve);
    return true;
}
bool nw_resolver_cancel(id resolver) {
    TirolResolver *r = resolver;
    if (!r || __atomic_exchange_n(&r->cancelled, true, __ATOMIC_SEQ_CST)) return false;
    NWUpdate discarded = takeHandler(r);
    if (discarded) Block_release(discarded);
    return true;
}

#ifdef TIROL_NETWORK_CONNECTIONS
#include "connection.inc"
#endif
