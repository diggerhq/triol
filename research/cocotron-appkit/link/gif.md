# GIF decoder bindings for Onyx2D

Run [the Onyx2D build](onyx.md) first. From research/cocotron-appkit
with the same LLVM 21.1.8 tools and a native C compiler, run the following
using fresh scratch paths outside the repository.

```sh
sha=b65b66b99f0424b93525f987386f22fc5efb9da2bfc92ad4a532249aaffbab0e
curl -fL "https://tarballs.nixos.org/sha256/$sha" -o "$scratch/giflib-6.1.3.tar.gz"
python3 -IB link/gif.py "$scratch/src" "$scratch/giflib-6.1.3.tar.gz" \
  "$scratch/onyx" "$scratch/gif-out"
```

The script checks the SourceForge giflib 6.1.3 release tarball by SHA-256
before extracting the decoder, allocator and portable reallocarray helper.
This MIT-licensed input is fetched from a Nix mirror. See upstream COPYING
and individual notices. No upstream code or binaries are committed.

A native host test feeds the decoder a two-pixel GIF through a memory
callback and checks raster indices, delay and transparency. A truncated
signature must be refused.

The ARM64 build uses Darwin headers from Darling. It recompiles
O2ImageSource_GIF.m with the same GIF header and checks all reader imports.
The diagnostic libgif.7.dylib (b57ddd14) exports four decoder names and
has nine flat imports. Onyx2D (8e037efd) binds all four strongly and
retains 1,562 exports and 341 flat imports. This is measured against the
standalone Onyx2D baseline, so the JPEG encoder's __elfcalls remains.

Both default strict links fail on undefined symbols. The script saves
their errors, then uses dynamic lookup for host inspection. Append
`--sdk "$sdk"` to try a strict decoder link against the I02 libSystem
tree and verify its nine bindings. No ARM64 execution or guest display
is tested. Keep all diagnostic images out of the guest store.
