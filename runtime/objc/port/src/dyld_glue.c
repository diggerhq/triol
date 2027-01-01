/* Tirol R01 port (original code, Apache-2.0): the dyld SPI libobjc (objc4-951)
   calls, built on what L02 (runtime/dyld) exports and on the loaded images'
   own load commands. All definitions are hidden: they resolve inside
   libobjc.A.dylib and are not exported.

   - _dyld_objc_register_callbacks (v4) is adapted onto L02's
     _dyld_objc_notify_register.
   - Section, segment, UUID and build-version lookups walk the mapped header.
   - Tirol has no dyld shared cache: every shared-cache query answers
     "none", which is objc4's own behaviour when the cache is absent. */
#include <stdbool.h>
#include <string.h>
#include <mach-o/loader.h>
#include <mach-o/dyld_priv.h>
#include <mach-o/getsect.h>
#include "tirol_objc_port.h"

#define HIDDEN __attribute__((visibility("hidden")))

/* ---- load-command walking ------------------------------------------------- */

static const struct load_command *first_lc(const struct mach_header *mh) {
    return (const struct load_command *)((const char *)mh + sizeof(struct mach_header_64));
}
#define FOR_EACH_LC(mh, lc)                                                        \
    for (const struct load_command *lc = first_lc(mh), *lc##_end = 0; !lc##_end;  \
         lc##_end = (const struct load_command *)1)                              \
        for (uint32_t lc##_i = 0; lc##_i < (mh)->ncmds;                             \
             lc##_i++, lc = (const struct load_command *)((const char *)lc + lc->cmdsize))

static intptr_t slide_of(const struct mach_header *mh) {
    FOR_EACH_LC(mh, lc) {
        if (lc->cmd != LC_SEGMENT_64) continue;
        const struct segment_command_64 *sg = (const void *)lc;
        if (sg->fileoff == 0 && sg->filesize != 0)
            return (intptr_t)mh - (intptr_t)sg->vmaddr;
    }
    tirol_objc_unsupported("objc_image_without_text");
}

static const struct segment_command_64 *find_seg(const struct mach_header *mh, const char *seg) {
    FOR_EACH_LC(mh, lc) {
        if (lc->cmd != LC_SEGMENT_64) continue;
        const struct segment_command_64 *sg = (const void *)lc;
        if (strncmp(sg->segname, seg, 16) == 0) return sg;
    }
    return NULL;
}

static const struct section_64 *find_sect(const struct mach_header *mh, const char *seg,
                                          const char *sect) {
    const struct segment_command_64 *sg = find_seg(mh, seg);
    if (!sg) return NULL;
    const struct section_64 *s = (const struct section_64 *)(sg + 1);
    for (uint32_t i = 0; i < sg->nsects; i++)
        if (strncmp(s[i].sectname, sect, 16) == 0) return &s[i];
    return NULL;
}

HIDDEN uint8_t *getsectiondata(const struct mach_header_64 *mh, const char *seg,
                               const char *sect, unsigned long *size) {
    const struct section_64 *s = find_sect((const struct mach_header *)mh, seg, sect);
    if (!s) { *size = 0; return NULL; }
    *size = s->size;
    return (uint8_t *)(uintptr_t)(s->addr + slide_of((const struct mach_header *)mh));
}

HIDDEN uint8_t *getsegmentdata(const struct mach_header_64 *mh, const char *seg,
                               unsigned long *size) {
    const struct segment_command_64 *sg = find_seg((const struct mach_header *)mh, seg);
    if (!sg) { *size = 0; return NULL; }
    *size = sg->vmsize;
    return (uint8_t *)(uintptr_t)(sg->vmaddr + slide_of((const struct mach_header *)mh));
}

/* Section names per kind, as dyld maps them (apple-oss-distributions/dyld,
   interface facts). ObjC sections live in any of the data segments. */
static const char *const kind_sect[_dyld_section_location_count] = {
    "__swift5_protos", "__swift5_proto", "__swift5_types", "__swift5_replace",
    "__swift5_replac2", "__swift5_acfuncs", "__objc_imageinfo", "__objc_selrefs",
    "__objc_msgrefs", "__objc_classrefs", "__objc_superrefs", "__objc_protorefs",
    "__objc_classlist", "__objc_nlclslist", "__objc_stublist", "__objc_catlist",
    "__objc_catlist2", "__objc_nlcatlist", "__objc_protolist", "__objc_fork_ok",
    "__objc_rawisa",
};

HIDDEN struct _dyld_section_info_result
_dyld_lookup_section_info(const struct mach_header *mh, _dyld_section_location_info_t info,
                          enum _dyld_section_location_kind kind) {
    (void)info; /* the notifier always passes NULL metadata; see below */
    struct _dyld_section_info_result r = {NULL, 0};
    if ((unsigned)kind >= _dyld_section_location_count)
        tirol_objc_unsupported("objc_section_kind");
    static const char *const text_segs[] = {"__TEXT", NULL};
    static const char *const data_segs[] = {"__DATA", "__DATA_CONST", "__DATA_DIRTY", NULL};
    const char *const *segs =
        kind <= _dyld_section_location_text_swift5_ac_funcs ? text_segs : data_segs;
    for (; *segs; segs++) {
        unsigned long size;
        uint8_t *p = getsectiondata((const struct mach_header_64 *)mh, *segs, kind_sect[kind], &size);
        if (p) { r.buffer = p; r.bufferSize = size; return r; }
    }
    return r;
}

HIDDEN bool _dyld_get_image_uuid(const struct mach_header *mh, uuid_t out) {
    FOR_EACH_LC(mh, lc) {
        if (lc->cmd != LC_UUID) continue;
        memcpy(out, ((const struct uuid_command *)lc)->uuid, 16);
        return true;
    }
    return false;
}

/* ---- platform and SDK versions --------------------------------------------- */

/* Platform, minimum OS and SDK of an image: LC_BUILD_VERSION, or for images
   built for macOS before 10.14, LC_VERSION_MIN_MACOSX (as dyld reads both). */
struct tirol_bv { uint32_t platform, minos, sdk; };
static struct tirol_bv build_version(const struct mach_header *mh) {
    FOR_EACH_LC(mh, lc) {
        if (lc->cmd == LC_BUILD_VERSION) {
            const struct build_version_command *bv = (const void *)lc;
            return (struct tirol_bv){bv->platform, bv->minos, bv->sdk};
        }
        if (lc->cmd == LC_VERSION_MIN_MACOSX) {
            const struct version_min_command *vm = (const void *)lc;
            return (struct tirol_bv){PLATFORM_MACOS, vm->version, vm->sdk};
        }
    }
    tirol_objc_unsupported("objc_no_build_version");
}

HIDDEN dyld_platform_t dyld_get_active_platform(void) {
    return build_version(_dyld_get_prog_image_header()).platform;
}

/* Version sets (platform 0xffffffff) map to their macOS member; dyld's table
   has more sets, and any other set traps rather than guessing. */
static bool macos_version_of(dyld_build_version_t v, uint32_t *out) {
    if (v.platform == PLATFORM_MACOS) { *out = v.version; return true; }
    if (v.platform != 0xffffffffu) return false; /* another platform: never matches */
    switch (v.version) {
    case 0x07e20901: *out = 0x000a0e00; return true; /* fall 2018: macOS 10.14 */
    case 0x07e40901: *out = 0x000b0000; return true; /* fall 2020: macOS 11.0 */
    }
    tirol_objc_unsupported("objc_version_set");
}

static bool at_least(const struct mach_header *mh, dyld_build_version_t v, bool sdk) {
    struct tirol_bv bv = build_version(mh);
    uint32_t want;
    if (bv.platform != PLATFORM_MACOS) tirol_objc_unsupported("objc_platform");
    if (!macos_version_of(v, &want)) return false;
    return (sdk ? bv.sdk : bv.minos) >= want;
}

HIDDEN bool dyld_sdk_at_least(const struct mach_header *mh, dyld_build_version_t v) {
    return at_least(mh, v, true);
}
HIDDEN bool dyld_program_sdk_at_least(dyld_build_version_t v) {
    return at_least(_dyld_get_prog_image_header(), v, true);
}
HIDDEN bool dyld_program_minos_at_least(dyld_build_version_t v) {
    return at_least(_dyld_get_prog_image_header(), v, false);
}

/* ---- no shared cache --------------------------------------------------------- */

HIDDEN bool dyld_shared_cache_some_image_overridden(void) { return false; }
HIDDEN bool _dyld_is_memory_immutable(const void *p, size_t n) { (void)p; (void)n; return false; }
HIDDEN const void *_dyld_get_shared_cache_range(size_t *len) { *len = 0; return NULL; }
HIDDEN const char *_dyld_get_objc_selector(const char *name) { (void)name; return NULL; }
HIDDEN void _dyld_for_each_objc_class(const char *n, void (^cb)(void *, bool, bool *)) { (void)n; (void)cb; }
HIDDEN void _dyld_for_each_objc_protocol(const char *n, void (^cb)(void *, bool, bool *)) { (void)n; (void)cb; }
HIDDEN uint32_t _dyld_objc_class_count(void) { return 0; }
HIDDEN bool _dyld_objc_uses_large_shared_cache(void) { return false; }
HIDDEN void *_dyld_for_objc_header_opt_rw(void) { return NULL; }
HIDDEN const void *_dyld_for_objc_header_opt_ro(void) { return NULL; }

/* L02's dlopen handle is opaque to libobjc; returning NULL makes objc4 fall
   back to treating the argument as a mach header (objc-runtime-new.mm). */
HIDDEN const struct mach_header *_dyld_get_dlopen_image_header(void *h) { (void)h; return NULL; }

/* ---- image notifications: v4 callbacks onto L02's notifier -------------------- */

/* objc4 passes a stack copy (objc-os.mm _objc_init): keep our own. The
   patch_class callback serves shared-cache roots, which Tirol lacks. */
static struct _dyld_objc_callbacks_v4 g_cbs;
static const struct _dyld_objc_callbacks_v4 *g_cb;

static void mapped(unsigned count, const char *const paths[], const struct mach_header *const mhs[]) {
    enum { CHUNK = 64 };
    struct _dyld_objc_notify_mapped_info infos[CHUNK];
    /* Every Tirol image is mutable already (no shared cache), so the block
       that marks one mutable has nothing to do. */
    _dyld_objc_mark_image_mutable mark = ^(uint32_t i) { (void)i; };
    for (unsigned done = 0; done < count;) {
        unsigned n = count - done < CHUNK ? count - done : CHUNK;
        for (unsigned i = 0; i < n; i++) {
            infos[i].mh = mhs[done + i];
            infos[i].path = paths[done + i];
            infos[i].sectionLocationMetadata = NULL;
            infos[i].dyldObjCRefsOptimized = 0;
            infos[i].flags = 0;
        }
        g_cb->mapped(n, infos, mark);
        done += n;
    }
}

static void init(const char *path, const struct mach_header *mh) {
    struct _dyld_objc_notify_mapped_info info = {mh, path, NULL, 0, 0};
    g_cb->init(&info);
}

static void unmapped(const char *path, const struct mach_header *mh) {
    g_cb->unmapped(path, mh);
}

HIDDEN void _dyld_objc_register_callbacks(const struct _dyld_objc_callbacks *cb) {
    if (cb->version != 4) tirol_objc_unsupported("objc_dyld_callbacks_version");
    if (g_cb) tirol_objc_unsupported("objc_dyld_callbacks_twice");
    g_cbs = *(const struct _dyld_objc_callbacks_v4 *)cb;
    g_cb = &g_cbs;
    _dyld_objc_notify_register(mapped, init, unmapped);
}
