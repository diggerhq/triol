# N01-1-1-2 · Darwin arm64 Objective-C encodings

Run `./check.sh` here with Python 3, clang and a host C11 compiler. Clang
cross-compiles vectors.m for arm64-apple-macosx11. The host test reads its
LLVM constants for @encode, sizeof and _Alignof and checks each encoding
followed by a frame offset and another type. A second build removes member
padding and must fail on Pad. No target binary runs.

`GSC_SCRATCH=/tmp/enc ./check.sh --full` additionally needs git, tar, network
and about 1.4 GB of scratch. Use an empty directory for the first run.
It archives both pinned layers outside the checkout, generates N01-1 headers,
compiles method.m against method_getTypeEncoding and builds exactly the
12 missing-header rows from N01-1. The compatibility layer's three source
patches target other files. Each successful object must have a thin arm64
MH_OBJECT header. See work/*.errors under scratch for diagnostics.
The command exits nonzero unless all twelve compile.

## Results and boundaries

See results.txt for the Linux clang 21.1.8 run. Four objects pass. Five
consumers have 233 calls through untyped IMPs. For example, NSCoder.m:121
calls an IMP with four arguments while objc4 defines IMP as void (*)(void).
GSFFIInvocation needs GNU forwarding and typed selectors, NSKVOSwizzling
needs nonportable method installation and tagged-pointer APIs, and
NSKeyValueCoding+Caching includes objc/slot.h. No replacement runtime
declarations or relaxed dispatch prototypes were used.

Use this header after GNUstep's common.h as the pinned consumers do.
The GNU qualifier masks supersede the NeXT masks in that context. Rebuild
callers with this header. Its iterator state is private to this shim and
cannot be interchanged with another runtime's layout or GSTypeEncoding.h.
No linking, selector forwarding, or guest execution was tested.

Inputs must be NUL-terminated and live throughout iteration. The walker
uses no global state or allocation. Invalid or unsupported sizes return
-1 and failed parses return null. Depth is limited to 64 and sizes to
INT_MAX. Bitfields assume unsigned int storage. Clang erases the base
type, as the separate widths probe demonstrates. Packed records, custom
alignment, vector extensions and GNU extended bitfields are outside the
profile. Bitfield iteration reports the containing byte.

## Sources

Original Apache-2.0 code and examples. Interface facts from Apple's
Objective-C Runtime Programming Guide (Type Encodings), objc4-951.7 public
headers, GNU runtime.h public declarations and masks (GCC 16.2) and the
pinned libs-base call sites. No runtime implementation copied. The target
profile follows spec/arm64 and AAPCS64 with Darwin scalar layouts checked
by clang. N01-1 supplies its pinned external inputs under their existing
licenses in scratch only. No SDK, generated headers or binaries vendored.

## Separate portable KVO probe

NSKVOSwizzling.m has a portable branch. With just
`-DNSKVO_FORCE_PORTABLE` it omits the encoding header and fails at lines
881 and 1167 on objc_sizeof_type. Appending `-include common.h -include
objc/encoding.h` restores the declarations and yields a thin arm64 object.
The full check tests this variant separately and keeps the unmodified
N01-1 configuration as the 12-file baseline.
