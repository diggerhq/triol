# Foundation/coding (N05)

Archiving and serialization for the Foundation layer, in plain C11 with no platform
dependencies: binary and XML property lists, JSON, and a keyed archiver/unarchiver with
secure coding. The object graph is reached only through `tc_runtime` / `tc_class`
(`include/tcoding.h`), so N02's real object model plugs in later; until then
`tests/stub_graph.*` stands in for it (see Stubs).

Run `./check.sh`. It builds with `-Werror` (plus ASan/UBSan when available), runs
`tests/test_main.c` (hand-derived goldens and negative controls), then
`tests/oracle.py`, which drives `tests/tc_tool` with `tests/vectors.json` and with
randomized inputs checked against Python's `plistlib` and `json` as independent
implementations.

## What is implemented

| Area | Entry points | Maps to |
|---|---|---|
| Binary plist `bplist00` read/write | `tc_bplist_write`, `tc_bplist_read`, `tc_plist_write/read` | NSPropertyListSerialization binary |
| XML plist 1.0 read/write | `tc_xmlplist_write`, `tc_xmlplist_read` | NSPropertyListSerialization XML |
| JSON read/write | `tc_json_read`, `tc_json_write`, `tc_json_is_valid` | NSJSONSerialization |
| Keyed archiving | `tc_archiver_new`, `tc_encode_*`, `tc_archiver_finish`, `tc_archive_root` | NSKeyedArchiver |
| Keyed unarchiving, secure coding | `tc_unarchiver_new`, `tc_decode_*`, `tc_unarchive_root`, allow-lists | NSKeyedUnarchiver, NSSecureCoding |
| NSCoder surface | `tc_coder` with object/conditional/bool/int/float/double/bytes, `tc_decode_object_array` | NSCoder keyed API |

Errors use Cocoa codes: 3840 read corrupt, 3851 write invalid, 4864 coder read
corrupt / unexpected class, 4866 coder invalid value (encode refused). Messages follow
swift-corelibs-foundation wording.

## Format rules (as implemented)

Binary plist, per CFBinaryPList: objects flattened pre-order (a dict emits itself, then
keys, then values); strings, numbers, dates and data are uniqued; booleans are two shared
objects; arrays, dicts and UIDs are not uniqued, and a container reached twice by pointer
gets a dead slot the way CF's writer produces one. Integers use 1/2/4/8 byte forms
(negatives always 8), values above INT64_MAX the 16-byte form; `tc_real32` writes
`0x22`. Non-ASCII strings are UTF-16BE. Smallest offset and ref widths, 32-byte trailer.

Number uniquing is a policy (`tc_unique_policy`): `TC_UNIQUE_CFEQUAL` (default, CF's
`CFEqual`, so `1` and `1.0` share one object), `TC_UNIQUE_TYPED` (Python plistlib's
behavior; the oracle uses it for byte-identity) and `TC_UNIQUE_IDENTITY`.

XML plist, per CFPropertyList: keys sorted, tab indent, reals `%.17g` shortened with
`nan`, `+infinity`, `-infinity`, dates truncated to whole seconds UTC, base64 lines of
`76 - 8*depth` (min 16) characters, `{CF$UID: n}` dicts read and written as UIDs.

JSON, per Foundation's JSONSerialization: `\/` unless `TC_JSON_NO_ESCAPE_SLASHES`,
control characters as lowercase `\u00xx`, pretty output 2-space with `" : "`, sorted keys
use numeric, case-insensitive ordering (ASCII case folding only). Doubles print shortest
round-trip digits: plain decimal for 1e-4 <= |x| < 2^53, otherwise exponent form
(`1e+20`, `1e-07`); `-0` kept. Reader detects UTF-8/16/32 with or without BOM, parses
integers as int64, then uint64, then double; errors are 3840 "... around character N.";
lone surrogate escapes are refused; top-level fragments need `TC_JSON_FRAGMENTS_ALLOWED`.

Keyed archives: top dict `$version` 100000, `$archiver` `NSKeyedArchiver`, `$top`,
`$objects` with `$null` at 0. An object's UID is reserved before it encodes itself
(cycles work); class dicts `{$classname, $classes}` are emitted once per class after the
object's children; `$class` is the last key; NSString/NSNumber/NSData are stored as plain
plist values; nil is UID 0; keys starting with `$` get an extra `$`. A conditional object
not otherwise encoded is omitted (no back-patching). Unarchiving checks `$archiver`,
`$version`, `$top`, `$objects`, resolves classes by `$classname` then `$classhints`, and
under secure coding refuses a class that does not adopt secure coding or is not kind-of
an allowed class, before any cached instance is returned and for plain plist values too
(code 4864, Foundation's message). Depth is capped at 512.

## UNSUPPORTED

Entry points outside this ticket call `tc_unsupported(token)`, which reports through the
hook set by `tc_set_unsupported_hook` (the guest maps it to `T0 UNSUPPORTED <token>`) and
fails with 4866: `bplist_set`, `plist_write_openstep`, `plist_read_openstep`, `json5`,
`json_top_dict_assumed`, `nscoder_objc_type` (the untyped `encodeValueOfObjCType:` path).

## Limits and unknowns (need a Mac to settle)

- Byte identity with Mac output is reasoned from CF's open source and checked against
  plistlib; no Mac-written archive has been compared. Unknowns: Apple's dictionary key
  order in binary output for larger dicts (we keep insertion order), whether Apple's
  NSNumber uniquing matches `CFEQUAL` in every case, and JSON double spelling on newer
  macOS (shortest round trip assumed).
- JSON integers beyond uint64 become doubles; Apple returns NSDecimalNumber.
- OpenStep plists, bplist sets, conditional back-patching and the old-style array
  encoding are not implemented.
- No guest run yet: the guest libSystem has no malloc/printf/strtod.

## Stubs

`tests/stub_graph.{h,c}` is a test-only object graph standing in for N02
(`frameworks/Foundation/core`): NSObject, NSString, NSNumber, NSData, NSMutableString,
NSArray, NSMutableArray, NSDictionary, NSDate, NSNull, and test classes Person (secure),
Gadget (secure, outside Person's allow-list) and Legacy (not secure). Nothing under
`src/` depends on it.
