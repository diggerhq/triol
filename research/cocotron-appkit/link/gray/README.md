# Ghostty titlebar gray constructor

This optional source file is separate from the pinned Cocotron build.
Ghostty 1.4.0 arm64 calls `CGColorCreateGenericGrayGamma2_2` from titlebar
button code at unslid PCs `0x100093b30` and `0x100094710`. Both calls target
stub `0x1008eef44`, slot `0x100f7bc50`, required import 1262 at ordinal 13.
The observed gray and alpha pairs in d0 and d1 are (0.95, 1) and (0, 0.45).
Both results are released by the caller.

The constructor selects the named gray profile, creates an owned color
and drops its temporary space reference even if color creation fails.
The distinction matters because pinned Onyx2D's O2ColorConversion.m
uses a different transfer function for ordinary GenericGray.

From `research/cocotron-appkit` run `sh link/gray/check.sh` with a host C
compiler (override with HOST_CC). Add `--arm64` for Clang, LLD and
qemu-aarch64 Linux user mode. The recording provider models ownership
and checks both component pairs, the profile identity and failures of
both allocations. Its declarations and implementation stay in tests.

For the Mach-O comparison, use unwrapped Clang 21.1.8 and LLVM 21.1.8.
First build the [unmodified diagnostic](https://github.com/diggerhq/triol/blob/9eb0bcb5449f41f640d4a7d4ccb551c845278c24/research/cocotron-appkit/link/graphics.md)
and retain the 79 objects. Use a new output directory and the pinned
Ghostty arm64 slice.

```sh
python3 -IB link/gray/diagnostic.py "$scratch/src" "$scratch/graphics" \
  "$scratch/gray" /path/to/ghostty-arm64
```

This compiles against real Cocotron headers. The original link must
reproduce its SHA-256 before adding the single object. The resulting
diagnostic SHA-256 was `4a7a4bfa4051c38c4b565ef88170d9ee949432879443c12d8bcfededd967f5ae`.
It matches 49 of 53 required names. The four CGS gaps remain. Both
images retain all 705 flat imports and must stay out of the guest store.
Neither test exercises actual rendering, macOS parity or a Ghostty launch.
