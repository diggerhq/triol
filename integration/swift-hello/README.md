# L15-5 · Swift hello through C06

The Swift program captures an Array and Dictionary in a closure and prints
two interpolated lines. The expected bytes in [vector.json](vector.json)
come from the example. I06 reference capture is pending. No Mac parity claim.

## Reproduce from the repository root

Use Linux x86-64 with git, curl, tar, CMake 4, Ninja, Perl, ed, unifdef,
libncursesw.so.6, Python 3.10+, clang, LLVM and LLD (including ld64.lld),
QEMU system AArch64 with virt-8.2, and rustup. Allow scratch space for
the Swift compiler, sources and build products. Use a fresh absolute D.

```sh
python3 -B integration/swift-hello/test_guest.py
rustup toolchain install 1.90.0 --profile minimal --target aarch64-unknown-none-softfloat
D=$(mktemp -d)
git fetch origin pull/270/head pull/342/head
git archive 20f4d7eaf8ef2b593d9cc6af6fe43fffb41209b3 runtime/swift | tar -xC "$D"
git archive 11a55a129bcd8b9455b5c0d964cffeb07ff916d7 runtime/tbd | tar -xC "$D"
"$D/runtime/swift/tools/build.sh"
integration/swift-hello/check.sh "$D"
```

Repeat just the last command to reuse the Core build. Each run reports
its own directory under D. Keep the binaries local. Inspect imports.txt,
loads.txt, negative.log, profile.json and boot-*.log there.

The compiler uses L15's open header tree and installed Swift module.
The explicit hello link takes the real Core and L15-4's generated C04
interface with all implicit library searches disabled. The negative
control reuses L15's Ninja link inputs in scratch to build a second Core,
checks that only `_swift_retain` disappeared from external definitions and
requires that precise undefined symbol from the same hello object. This
is a host link check. A guest rejection before binding cannot verify dyld.

The adapter copies C06's kernel to scratch, assigns its program and dylib
slots to hello and Swift Core under their guest paths and keeps only the
first launch. C04 and C05 come from C06's fixture builder. The names
`c06prog` and `libc06.dylib` are build slots only. No substitute provider
for Core's dependencies is injected. The diagnostic build runs under
A08's QEMU command with fresh challenge bytes. Any stop returns nonzero.
Success requires all three boots of the same ELF, exact stdout, no stderr,
guest exit 0 and clean teardown. The host-only tests exercise the parser.

## Origin

Original Apache-2.0 example and checks. The scratch adapter uses this
repository's C06 and A08. The negative link follows L15-4's relink.py.
See the pinned runtime/swift/pins.tsv and both runtime PROVENANCE.json
files for source pins and licenses. Swift 6.4.4 is open source under
Apache-2.0 with Swift Runtime Library Exception. No SDK or binaries here.

## First stop · C06

[Recorded output](evidence.txt) shows a 9,536,672-byte allocation failure
before START. C06's `store` copies each image with `b.to_vec()` into a
4 MiB arena. The allocation matches the entire installed Core. The panic
halts the CPU, so the verifier times out after 15 seconds and saves serial.
No guest binding, print or exit has been observed.

With `EMBED_CORE=1 integration/swift-hello/check.sh "$D"`, the embedded
kernel already exceeds C06's bootstrap limit before QEMU starts. The
default diagnostic therefore supplies the unchanged Core as a second
QEMU raw loader input at physical 0x50000000. Only the scratch kernel
reads it via the existing free-RAM linear map. It checks that the bytes
lie above both frame pools and within the mapping. The single vCPU
only borrows them after that check and no device writes them after boot.
The input page, store copy, heap limit and launch path are unchanged.

Proposed C06 child L15-5-1 in integration/dynamic: support large guest
images outside the bootstrap ELF and size the store, heap and mappings
for Swift. Re-run against the real L15, C04, L08 and R01 providers.
