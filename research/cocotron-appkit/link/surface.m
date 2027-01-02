// Local CPU surfaces only. No shared handles, driver connection or GPU work.
#import <IOSurface/IOSurface.h>
#import <IOSurface/IOSurfaceObjC.h>
#import <IOSurface/IOSurfacePriv.h>
#include <pthread.h>
#include <IOKit/IOReturn.h>
#include "surface.h"
#include "surface_sync.h"

static struct listeners clients;

void _IOSurfaceSetGPUCallbacks(const _IOSurfaceGPUCallbacks *entry) {
    @synchronized([IOSurface class]) { subscribe(&clients, entry); }
}

static struct listeners snapshot(void) {
    @synchronized([IOSurface class]) { return clients; }
}

// Local storage has no exportable GPU handle. A texture must use
// the copy path. There is no fd to transfer or remote reader to notify.
bool _IOSurfaceGetDMABuf(IOSurfaceRef surface, size_t index, _IOSurfaceDMABuf *out) {
    return false;
}
bool _IOSurfaceIsShared(IOSurfaceRef surface) { return false; }

typedef struct {
    struct pixels pixels;
    NSMutableDictionary *attachments;
    pthread_t syncing;
} Storage;

#define STORE ((Storage *)_impl)
#define PIXELS (STORE->pixels)

// api.m uses this to select alignment for exportable buffers.
bool _IOSurfaceDMABufAvailable(void) { return false; }

static int parse_plane(id dict, struct plane *out) {
    if (![dict isKindOfClass:[NSDictionary class]] || [dict count] != 6) return 0;
    const CFStringRef keys[] = {kIOSurfacePlaneWidth, kIOSurfacePlaneHeight,
        kIOSurfacePlaneBytesPerElement, kIOSurfacePlaneBytesPerRow,
        kIOSurfacePlaneOffset, kIOSurfacePlaneSize};
    size_t fields[6];
    for (unsigned i = 0; i < 6; ++i) {
        id n = [dict objectForKey:(id)keys[i]];
        if (![n isKindOfClass:[NSNumber class]] || [n longLongValue] < 0) return 0;
        fields[i] = [n unsignedLongLongValue];
    }
    *out = (struct plane){fields[0], fields[1], fields[2], fields[3], fields[4], fields[5]};
    return 1;
}

@implementation IOSurface
- (instancetype)initWithProperties:(NSDictionary *)properties {
    self = [super init];
    if (!self) return nil;
    _impl = calloc(1, sizeof(Storage));
    if (!_impl) goto fail;
    id planes = [properties objectForKey:(id)kIOSurfacePlaneInfo];
    for (id key in properties) {
        if ([key isEqual:(id)kIOSurfacePlaneInfo]) continue;
        if (![key isEqual:(id)kIOSurfaceWidth] && ![key isEqual:(id)kIOSurfaceHeight] &&
            ![key isEqual:(id)kIOSurfaceBytesPerRow] && ![key isEqual:(id)kIOSurfaceBytesPerElement] &&
            ![key isEqual:(id)kIOSurfacePixelFormat] && ![key isEqual:(id)kIOSurfaceAllocSize])
            goto fail;
        id number = [properties objectForKey:key];
        if (![number isKindOfClass:[NSNumber class]] || [number longLongValue] < 0) goto fail;
    }
#define VALUE(key) [[properties objectForKey:(id)kIOSurface##key] unsignedLongLongValue]
    if (planes) {
        struct plane layout[2];
        if (![planes isKindOfClass:[NSArray class]] || [planes count] != 2 ||
            [properties objectForKey:(id)kIOSurfaceBytesPerRow] ||
            [properties objectForKey:(id)kIOSurfaceBytesPerElement] ||
            !parse_plane([planes objectAtIndex:0], &layout[0]) ||
            !parse_plane([planes objectAtIndex:1], &layout[1]) ||
            !allocate_420(&PIXELS, VALUE(Width), VALUE(Height), VALUE(AllocSize),
                          VALUE(PixelFormat), layout)) goto fail;
    } else if (!allocate_pixels(&PIXELS, VALUE(Width), VALUE(Height), VALUE(BytesPerElement),
                         VALUE(BytesPerRow), VALUE(AllocSize), VALUE(PixelFormat))) goto fail;
#undef VALUE
    STORE->attachments = [[NSMutableDictionary alloc] init];
    if (STORE->attachments) return self;
fail:
    [self release];
    return nil;
}
- (void)dealloc {
    if (_impl) {
        if (STORE->attachments) {
            struct listeners list = snapshot();
            forget_copies(&list, (IOSurfaceRef)self);
        }
        [STORE->attachments release];
#ifdef TIROL_SURFACE_ENTRY
        if (release_pixels(&PIXELS)) __builtin_trap();
#else
        free(PIXELS.data);
#endif
        free(_impl);
    }
    [super dealloc];
}
#ifdef TIROL_SURFACE_ENTRY
- (kern_return_t)tirolClaim:(mach_port_t)token tag:(int)tag flags:(uint32_t)flags {
    @synchronized(self) {
        return _impl ? claim_pixels(&PIXELS.mapping, token, tag, flags) : KERN_INVALID_ARGUMENT;
    }
}
#endif
- (NSUInteger)planeCount { return plane_count(&PIXELS); }
- (NSInteger)widthOfPlaneAtIndex:(NSUInteger)i { return plane_geometry(&PIXELS, i).width; }
- (NSInteger)heightOfPlaneAtIndex:(NSUInteger)i { return plane_geometry(&PIXELS, i).height; }
- (NSInteger)bytesPerElementOfPlaneAtIndex:(NSUInteger)i { return plane_geometry(&PIXELS, i).element; }
- (NSInteger)bytesPerRowOfPlaneAtIndex:(NSUInteger)i { return plane_stride(&PIXELS, i); }
- (void *)baseAddressOfPlaneAtIndex:(NSUInteger)i { return plane_base(&PIXELS, i); }
- (int32_t)localUseCount { @synchronized(self) { return PIXELS.users; } }
- (NSInteger)width { return PIXELS.width; }
- (NSInteger)height { return PIXELS.height; }
- (NSInteger)bytesPerRow { return PIXELS.stride; }
- (NSInteger)bytesPerElement { return PIXELS.element; }
- (NSInteger)allocationSize { return PIXELS.size; }
- (void *)baseAddress { return PIXELS.data; }
- (OSType)pixelFormat { return PIXELS.format; }
- (uint32_t)seed { @synchronized(self) { return PIXELS.seed; } }
- (void)setAttachment:(id)value forKey:(NSString *)key {
    @synchronized(self) { [STORE->attachments setObject:value forKey:key]; }
}
- (id)_copyAttachmentForKey:(NSString *)key {
    @synchronized(self) { return [[STORE->attachments objectForKey:key] retain]; }
}
- (void)incrementUseCount {
    @synchronized(self) { if (PIXELS.users < INT32_MAX) ++PIXELS.users; }
}
- (void)decrementUseCount {
    @synchronized(self) { if (PIXELS.users > 0) --PIXELS.users; }
}
- (BOOL)isInUse { @synchronized(self) { return PIXELS.users > 0; } }
- (kern_return_t)lockWithOptions:(IOSurfaceLockOptions)flags seed:(uint32_t *)seed {
    if (flags & ~3u) return KERN_FAILURE;
    pthread_t caller = pthread_self();
    uint64_t observed;
    @synchronized(self) {
        if (PIXELS.lock || (STORE->syncing && STORE->syncing != caller))
            return kIOReturnCannotLock;
        if (STORE->syncing)
            return access_pixels(&PIXELS, 1, flags & ~kIOSurfaceLockAvoidSync, seed) ? KERN_SUCCESS : kIOReturnCannotLock;
        if (PIXELS.pending && (flags & kIOSurfaceLockAvoidSync)) return kIOReturnCannotLock;
        observed = PIXELS.reported;
        STORE->syncing = caller;
    }
    // A writeback may acquire a nested write lock on this surface.
    struct listeners list = snapshot();
    synchronize_copies(&list, (IOSurfaceRef)self, flags & kIOSurfaceLockAvoidSync);
    @synchronized(self) {
        STORE->syncing = NULL;
        return complete_sync(&PIXELS, observed, flags, seed) ? KERN_SUCCESS : kIOReturnCannotLock;
    }
}
- (kern_return_t)unlockWithOptions:(IOSurfaceLockOptions)flags seed:(uint32_t *)seed {
    @synchronized(self) {
        if (STORE->syncing && STORE->syncing != pthread_self()) return kIOReturnCannotLock;
        return access_pixels(&PIXELS, 0, flags, seed) ? KERN_SUCCESS : KERN_FAILURE;
    }
}
- (kern_return_t)setPurgeable:(IOSurfacePurgeabilityState)next oldState:(IOSurfacePurgeabilityState *)old {
    @synchronized(self) {
        if (STORE->syncing && next == 2) return kIOReturnCannotLock;
        return purge_pixels(&PIXELS, next, old) ? KERN_SUCCESS : KERN_FAILURE;
    }
}
- (void)tirolGPUWriteDirect:(BOOL)direct {
    @synchronized(self) { gpu_write(&PIXELS, direct); }
}
- (BOOL)tirolPendingWrite {
    @synchronized(self) { return PIXELS.pending != 0; }
}
- (mach_port_t)createMachPort { return MACH_PORT_NULL; }
- (instancetype)initWithMachPort:(mach_port_t)port { [self release]; return nil; }
@end

bool _IOSurfaceHasPendingGPUWrite(IOSurfaceRef surface) {
    return [(IOSurface *)surface tirolPendingWrite];
}
void _IOSurfaceGPUDidWrite(IOSurfaceRef surface) {
    [(IOSurface *)surface tirolGPUWriteDirect:NO];
}
void _IOSurfaceGPUDidWriteMemory(IOSurfaceRef surface) {
    [(IOSurface *)surface tirolGPUWriteDirect:YES];
}

#ifdef TIROL_SURFACE_ENTRY
kern_return_t IOSurfaceSetOwnershipIdentity(IOSurfaceRef surface, mach_port_t token,
                                            int tag, uint32_t flags) {
    if (!surface || ![(id)surface isKindOfClass:[IOSurface class]]) return KERN_INVALID_ARGUMENT;
    return [(IOSurface *)surface tirolClaim:token tag:tag flags:flags];
}
#endif
