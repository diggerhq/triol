/* Tirol R01 (original): Mach-O file format structures (public format facts). */
#ifndef _TIROL_MACHO_LOADER_H
#define _TIROL_MACHO_LOADER_H
#include <stdint.h>
#include <mach/machine.h>
#include <mach/vm_prot.h>
struct mach_header { uint32_t magic; cpu_type_t cputype; cpu_subtype_t cpusubtype; uint32_t filetype, ncmds, sizeofcmds, flags; };
struct mach_header_64 { uint32_t magic; cpu_type_t cputype; cpu_subtype_t cpusubtype; uint32_t filetype, ncmds, sizeofcmds, flags, reserved; };
#define MH_MAGIC 0xfeedface
#define MH_CIGAM 0xcefaedfe
#define MH_MAGIC_64 0xfeedfacf
#define MH_CIGAM_64 0xcffaedfe
#define MH_OBJECT 0x1
#define MH_EXECUTE 0x2
#define MH_DYLIB 0x6
#define MH_DYLINKER 0x7
#define MH_BUNDLE 0x8
#define MH_DYLIB_STUB 0x9
#define MH_PIE 0x200000
struct load_command { uint32_t cmd, cmdsize; };
#define LC_REQ_DYLD 0x80000000
#define LC_SEGMENT 0x1
#define LC_SYMTAB 0x2
#define LC_UNIXTHREAD 0x5
#define LC_DYSYMTAB 0xb
#define LC_LOAD_DYLIB 0xc
#define LC_ID_DYLIB 0xd
#define LC_LOAD_DYLINKER 0xe
#define LC_LOAD_WEAK_DYLIB (0x18 | LC_REQ_DYLD)
#define LC_SEGMENT_64 0x19
#define LC_UUID 0x1b
#define LC_RPATH (0x1c | LC_REQ_DYLD)
#define LC_CODE_SIGNATURE 0x1d
#define LC_REEXPORT_DYLIB (0x1f | LC_REQ_DYLD)
#define LC_LOAD_UPWARD_DYLIB (0x23 | LC_REQ_DYLD)
#define LC_MAIN (0x28 | LC_REQ_DYLD)
#define LC_BUILD_VERSION 0x32
#define LC_VERSION_MIN_MACOSX 0x24
union lc_str { uint32_t offset; };
struct segment_command { uint32_t cmd, cmdsize; char segname[16]; uint32_t vmaddr, vmsize, fileoff, filesize; vm_prot_t maxprot, initprot; uint32_t nsects, flags; };
struct segment_command_64 { uint32_t cmd, cmdsize; char segname[16]; uint64_t vmaddr, vmsize, fileoff, filesize; vm_prot_t maxprot, initprot; uint32_t nsects, flags; };
struct section { char sectname[16], segname[16]; uint32_t addr, size, offset, align, reloff, nreloc, flags, reserved1, reserved2; };
struct section_64 { char sectname[16], segname[16]; uint64_t addr, size; uint32_t offset, align, reloff, nreloc, flags, reserved1, reserved2, reserved3; };
struct dylib { union lc_str name; uint32_t timestamp, current_version, compatibility_version; };
struct dylib_command { uint32_t cmd, cmdsize; struct dylib dylib; };
struct uuid_command { uint32_t cmd, cmdsize; uint8_t uuid[16]; };
struct version_min_command { uint32_t cmd, cmdsize, version, sdk; };
struct build_version_command { uint32_t cmd, cmdsize, platform, minos, sdk, ntools; };
#define SECTION_TYPE 0x000000ff
#define S_REGULAR 0x0
#define S_CSTRING_LITERALS 0x2
#define S_LITERAL_POINTERS 0x5
#define S_MOD_INIT_FUNC_POINTERS 0x9
#define S_INIT_FUNC_OFFSETS 0x16
#define SEG_TEXT "__TEXT"
#define SEG_DATA "__DATA"
#define SEG_OBJC "__OBJC"
#define PLATFORM_MACOS 1
#endif
