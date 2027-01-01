# CoreFoundation hello in the guest

Claimed [R03-2](../../first-wave/next/R03-2.md) on `worker/R03-2`.

## Boundary

Real execution is blocked on R03. At base 72d960ac there is no
frameworks/CoreFoundation, runtime/tbd or integration/objc-hello. R03 at
df9f05c082558e9276fcea33d299b2d5c9d71de4 provides an open probe header
and host checks only. R01-1 at dec4e26ea1130bb382a1afc9016cba0a9c222196
has hello.m and a README, with no runner. Use C06 directly until then.

## Reproduce from the repository root

Use the repository Rust toolchain, bash, Python 3, clang, LLVM, lld and
QEMU as for C06. The first line of check output names the temporary
directory with the generated TBD, images and T0 runner logs.

```sh
integration/cf-hello/check.sh
pin=df9f05c082558e9276fcea33d299b2d5c9d71de4
git fetch origin "$pin"
header=$(mktemp)
git show "$pin:frameworks/CoreFoundation/probe/cf_api.h" > "$header"
R03_HEADER="$header" integration/cf-hello/check.sh
```

Both commands exercise a test double. The first uses tests/api.h if the
R03 header is absent. For real integration set R03_DYLIB to the built
guest framework binary and R03_HEADER to the open probe header. An explicit
missing input fails. The provider must fit C06's slide layout and the store
currently contains only main, libSystem, the framework and dyld. Additional
dependencies need C06 integration. The real run has no fallback to the double.

The sample serializes two strings to XML, checks format and equality on
decode, then formats the decoded values and count. CFShow gets the ASCII
region so stderr needs no Unicode escaping. expected.json is from the spec.
Mac capture awaits I06. The T0 oracle currently expects CFShow to write
text and newline separately, which needs verification with R03.

## Evidence and limits

On x86_64 Linux with Rust 1.90.0, LLVM 21.1.8 and QEMU 11.1.2, the pinned
header run produced evidence.txt (serial excerpts with CRLF normalized,
duplicate transcripts omitted, hashes over original bytes). C06 stages the
framework at its install name in a scratch kernel copy. The neg-good-fixup
feature keeps launch 4 intact. Launches 1, 2 and 4 returned 0 on both slide
sets across three boots. Launch 3 omitted the framework and failed with
MISSING_DYLIB. Changing UTF-8 to Latin-1 preserved the count and status
but failed the positive stdout comparison on the first write.

tests/provider.c only exercises guest calls, varargs, encoding, output
and the grader. Its plist snapshot, single-use buffers and no-op release
cannot validate XML, ownership, bridging or real CF semantics.

All new sources are original under the repository Apache-2.0 license.
ABI facts follow R03's probe and public CF interfaces. The install name
comes from research/darling-userland/TABLE.md. Build and loader conventions
follow integration/dynamic. No SDK, binaries or external sources included.
