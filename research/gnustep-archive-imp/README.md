# N01-1-1-2-1 — GNUstep archive IMP calls

Run `research/gnustep-archive-imp/check.sh` from the repository root on Linux
with Git, tar, a host C compiler, Python 3.10+ and Clang 19 with resource
headers. Allow network access for pinned public sources and prerequisite
commits. Set GSC_SCRATCH to reuse a source cache. The printed run directory
holds all generated headers, logs, probes, patched sources and objects.

## Evidence

[results.txt](results.txt) records the compile-only run. The 24 earlier
patched files and these five are disjoint. First replay #376 including
#336 and compare its full 280-row results with the pinned table. Then add
#383's encoding include path for these five files only. No earlier object
is replaced. Count only thin arm64 MH_OBJECTs.

[audit.tsv](audit.tsv) uses one-based lines in libs-base base-1_32_0.
The checker matches each uncast diagnostic to its argument list. The
NSPortCoder call starting on line 1316 opens its arguments on 1317.
Eight calls through already typed tag deserializers remain unchanged.

For each call the checker resolves the literal selector or preceding SEL
assignment in the original source. It extracts the declaration from NSData.h,
NSCoder.h or NSDistantObject.h. Clang emits Objective-C method metadata
for that declaration and independently for a probe built from the applied
cast, requiring id and SEL as the hidden arguments. The #383 walker splits
both encodings into qualified types. Compare types, frame sizes and offsets,
then check source type spellings because object encodings erase class and
protocol names. Only whitespace and nullability are ignored in spelling.
Regenerate the complete TSV in scratch and require byte equality.

Two upstream nil-object calls (NSArchiver.m:827 and NSPortCoder.m:1484)
supply a fourth argument to serializeTypeTag:. Fold _GSC_X_0 into the
single tag as in the sibling pointer cases. NSData.h defines it as zero,
so the byte is unchanged. The checker permits only these edits and casts.
The negative tests mutate the first patch's return type and remove its
first cast independently.

## Boundary

The public objc4-951.7 headers stand in for R01. The target is
arm64-apple-macosx11 with the pinned Darling headers. No target linking,
execution, dynamic override checks or archive round-trip claims.
See [PROVENANCE.json](PROVENANCE.json) for pins and licensing. The patches
carry LGPL-2.0-or-later notices and upstream COPYING.LIB is unchanged.
