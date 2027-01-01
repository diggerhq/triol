/* Tirol R01 port shim (original declarations). The dyld SPI that libobjc
   consumes. Names, argument order and struct layouts are interface facts read
   from Apple's APSL dyld (apple-oss-distributions/dyld, include/mach-o/
   dyld_priv.h), per docs/decisions.md A11 q2. L02 (runtime/dyld) provides the
   notifier; runtime/objc/port/src/dyld_glue.c provides the rest. */
/* Freestanding loader clients need only the legacy lookup key. */
#ifdef TIROL_DYLD_NAMES_ONLY
#define TIROL_DYLD_CACHE_OVERRIDE_LOOKUP "__dyld_shared_cache_some_image_overridden"
#else
#ifndef _TIROL_MACHO_DYLD_PRIV_H
#define _TIROL_MACHO_DYLD_PRIV_H
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <mach-o/dyld.h>
#include <uuid/uuid.h>
__BEGIN_DECLS
typedef struct _dyld_section_location_info_s *_dyld_section_location_info_t;
enum _dyld_section_location_kind {
    _dyld_section_location_text_swift5_protos = 0x0,
    _dyld_section_location_text_swift5_proto,
    _dyld_section_location_text_swift5_types,
    _dyld_section_location_text_swift5_replace,
    _dyld_section_location_text_swift5_replace2,
    _dyld_section_location_text_swift5_ac_funcs,
    _dyld_section_location_objc_image_info,
    _dyld_section_location_data_sel_refs,
    _dyld_section_location_data_msg_refs,
    _dyld_section_location_data_class_refs,
    _dyld_section_location_data_super_refs,
    _dyld_section_location_data_protocol_refs,
    _dyld_section_location_data_class_list,
    _dyld_section_location_data_non_lazy_class_list,
    _dyld_section_location_data_stub_list,
    _dyld_section_location_data_category_list,
    _dyld_section_location_data_category_list2,
    _dyld_section_location_data_non_lazy_category_list,
    _dyld_section_location_data_protocol_list,
    _dyld_section_location_data_objc_fork_ok,
    _dyld_section_location_data_raw_isa,
    _dyld_section_location_count,
};
struct _dyld_section_info_result { void *buffer; size_t bufferSize; };
struct _dyld_section_info_result _dyld_lookup_section_info(const struct mach_header *mh,
        _dyld_section_location_info_t locationHandle, enum _dyld_section_location_kind kind);

typedef void (*_dyld_objc_notify_mapped)(unsigned, const char *const[], const struct mach_header *const[]);
typedef void (*_dyld_objc_notify_init)(const char *, const struct mach_header *);
typedef void (*_dyld_objc_notify_unmapped)(const char *, const struct mach_header *);
typedef void (*_dyld_objc_notify_patch_class)(const struct mach_header *, void *, const struct mach_header *, const void *);
struct _dyld_objc_notify_mapped_info {
    const struct mach_header *mh;
    const char *path;
    _dyld_section_location_info_t sectionLocationMetadata;
    uint32_t dyldObjCRefsOptimized : 1, flags : 31;
};
typedef void (*_dyld_objc_notify_mapped2)(unsigned, const struct _dyld_objc_notify_mapped_info[]);
typedef void (*_dyld_objc_notify_init2)(const struct _dyld_objc_notify_mapped_info *);
typedef void (^_dyld_objc_mark_image_mutable)(uint32_t objcImageIndex);
typedef void (*_dyld_objc_notify_mapped3)(unsigned, const struct _dyld_objc_notify_mapped_info[], _dyld_objc_mark_image_mutable);
void _dyld_objc_notify_register(_dyld_objc_notify_mapped, _dyld_objc_notify_init, _dyld_objc_notify_unmapped);
struct _dyld_objc_callbacks { uintptr_t version; };
struct _dyld_objc_callbacks_v4 {
    uintptr_t version; /* == 4 */
    _dyld_objc_notify_mapped3 mapped;
    _dyld_objc_notify_init2 init;
    _dyld_objc_notify_unmapped unmapped;
    _dyld_objc_notify_patch_class patches;
};
typedef struct _dyld_objc_callbacks _dyld_objc_callbacks;
typedef struct _dyld_objc_callbacks_v4 _dyld_objc_callbacks_v4;
void _dyld_objc_register_callbacks(const struct _dyld_objc_callbacks *);

intptr_t _dyld_get_image_slide(const struct mach_header *);
const char *dyld_image_path_containing_address(const void *);
const struct mach_header *dyld_image_header_containing_address(const void *);
const struct mach_header *_dyld_get_prog_image_header(void);
const struct mach_header *_dyld_get_dlopen_image_header(void *);
typedef uint32_t dyld_platform_t;
typedef struct { dyld_platform_t platform; uint32_t version; } dyld_build_version_t;
dyld_platform_t dyld_get_active_platform(void);
bool dyld_sdk_at_least(const struct mach_header *, dyld_build_version_t);
bool dyld_program_sdk_at_least(dyld_build_version_t);
bool dyld_program_minos_at_least(dyld_build_version_t);
/* Tirol: version-set tokens; the port answers "at least" for every set. */
#define dyld_fall_2018_os_versions ((dyld_build_version_t){0xffffffff, 0x07e20901})
#define dyld_fall_2020_os_versions ((dyld_build_version_t){0xffffffff, 0x07e40901})
#define dyld_platform_version_macOS_10_11 ((dyld_build_version_t){1, 0x000a0b00})
#define dyld_platform_version_macOS_10_12 ((dyld_build_version_t){1, 0x000a0c00})
#define dyld_platform_version_macOS_10_13 ((dyld_build_version_t){1, 0x000a0d00})
#define dyld_platform_version_iOS_10_0 ((dyld_build_version_t){2, 0x000a0000})
#define dyld_platform_version_tvOS_10_0 ((dyld_build_version_t){3, 0x000a0000})
#define dyld_platform_version_watchOS_3_0 ((dyld_build_version_t){4, 0x00030000})
#define dyld_platform_version_bridgeOS_2_0 ((dyld_build_version_t){5, 0x00020000})
bool dyld_shared_cache_some_image_overridden(void);
bool _dyld_is_memory_immutable(const void *, size_t);
bool _dyld_get_image_uuid(const struct mach_header *, uuid_t);
const void *_dyld_get_shared_cache_range(size_t *);
const char *_dyld_get_objc_selector(const char *);
void _dyld_for_each_objc_class(const char *, void (^)(void *, bool, bool *));
void _dyld_for_each_objc_protocol(const char *, void (^)(void *, bool, bool *));
uint32_t _dyld_objc_class_count(void);
bool _dyld_objc_uses_large_shared_cache(void);
void *_dyld_for_objc_header_opt_rw(void);
const void *_dyld_for_objc_header_opt_ro(void);
__END_DECLS
#endif
#endif /* TIROL_DYLD_NAMES_ONLY */
