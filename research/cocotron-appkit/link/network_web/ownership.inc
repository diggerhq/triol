// SPDX-License-Identifier: Apache-2.0
#include <pthread.h>

// Network handles from other providers can have unrelated layouts. Compare
// addresses against our live objects before sending any message or reading
// any ivar. As with the Network ABI, the caller holds the input for the call.
@interface TirolProviderObject : NSObject {
@public
    TirolProviderObject *next;
    Class kind;
}
@end

static pthread_mutex_t registryLock = PTHREAD_MUTEX_INITIALIZER;
static TirolProviderObject *objects;
@implementation TirolProviderObject
- (id)init {
    self = [super init];
    if (self) {
        kind = [self class];
        pthread_mutex_lock(&registryLock);
        next = objects;
        objects = self;
        pthread_mutex_unlock(&registryLock);
    }
    return self;
}
- (void)dealloc {
    pthread_mutex_lock(&registryLock);
    TirolProviderObject **link = &objects;
    while (*link && *link != self) link = &(*link)->next;
    if (*link) *link = next;
    pthread_mutex_unlock(&registryLock);
    [super dealloc];
}
@end

static bool ownsHandle(id candidate, Class expected) {
    if (!candidate) return false;
    pthread_mutex_lock(&registryLock);
    TirolProviderObject *p = objects;
    while (p && p != candidate) p = p->next;
    bool found = p && p->kind == expected;
    pthread_mutex_unlock(&registryLock);
    return found;
}
