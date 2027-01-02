# TIFF imports in ARM64 Onyx2D

Run the [Onyx2D probe](onyx.md) first. Use the same unwrapped LLVM 21.1.8
tools with CMake and Ninja, from research/cocotron-appkit.

```sh
git clone --depth 1 --branch v4.7.2 https://github.com/libsdl-org/libtiff.git "$scratch/tiff"
python3 -IB link/tiff.py "$scratch/src" "$scratch/tiff" "$scratch/onyx" "$scratch/tiff-out" --jobs 8
```

The probe builds the C archive with external compression libraries disabled.
It rebuilds O2TIFFImageDirectory.m against the generated ARM64 headers
without the DARLING host-header workaround. Its undefined names must match
the original unit exactly. All 16 TIFF imports bind at ordinal one, with
1,562 Onyx2D exports unchanged. The 329 remaining flat imports include
the weak vchroot reference. This is a separate relink from the JPEG, PNG
and GIF measurement.

The default run records both strict failures before inspecting diagnostic
images. Append `--sdk "$sdk"` with the I02 library tree and a fresh output
directory to require all 30 TIFF provider imports to bind to libSystem.
The install identity and versions are local to the probe. Onyx2D still
requires dynamic lookup. Keep the outputs on the host. This verifies
bindings only and does not test decoding or rendering.

The pinned upstream source is subject to the libtiff license in LICENSE.md.
No upstream source or binary is included here.
