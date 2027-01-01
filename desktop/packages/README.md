# desktop/packages (H03): application bundles and disk images

A read-only subset: open one unencrypted disk image format and one filesystem, validate the
application's Info.plist, find its executable inside the bundle, pick the slice this profile
can run, and launch that slice, unchanged, through the normal loader (C05 on the C06 kernel).

```
desktop/packages/check.sh     # everything below (~15 s warm)
```

## What is supported

| Layer | Accepted | Refused |
|---|---|---|
| Image (`src/udif.rs`) | UDIF v4, one whole-disk `blkx` table, raw / zero / ignore / comment chunks, CRC-32 checksums checked | encrypted (`encrcdsa`, `cdsaencr`), compressed chunks (zlib, bzip2, LZFSE, LZMA, ADC), segmented images, resource forks, partition maps (more than one `blkx`), any size that does not add up |
| Filesystem (`src/hfs.rs`) | HFS+ (`H+`) and HFSX (`HX`), cleanly unmounted, forks in at most eight extents | journaled or not cleanly unmounted volumes, extents overflow, HFS+ compression, hard links, special files, symbolic links on a path, broken B-tree chains |
| Property list (`src/plist.rs`) | XML plists, UTF-8, the standard value types | binary plists, duplicate keys, unknown entities, CDATA, comments, processing instructions, depth over 32 |
| Bundle (`src/bundle.rs`) | exactly one `*.app` folder at the volume root; `CFBundlePackageType` `APPL`; `CFBundleExecutable` a single name in `Contents/MacOS`, executable | several apps, `.app` symlinks, names with `/`, `.`/`..`, control characters, files without execute permission |
| Slice (`src/macho.rs`) | thin arm64, or the arm64 (ALL/V8) slice of a universal file | arm64e-only, x86_64-only, 32-bit, overlapping, misaligned, out-of-file or duplicate slices, a slice whose header disagrees with its fat entry, non-executables |

Every refusal is an `Error` with a T0-safe code (`PKG_UNSUPPORTED`, `PKG_MALFORMED`,
`PKG_SIZE`, `PKG_ESCAPE`, `PKG_PLIST`, `PKG_NOT_FOUND`, `PKG_NO_SLICE`, `PKG_CHECKSUM`,
`PKG_CAPACITY`) and a fixed detail string. The library is `no_std`, allocation-free and
`forbid(unsafe_code)`; the guest kernel uses it directly. APFS is not read.

## The application

`fixtures/` holds an original program (`hello.c`) and two decoys, all built here:
`Hello.app/Contents/MacOS/Hello` is a universal file with an x86_64 decoy, an arm64e decoy
and the arm64 program, in that order. Both decoys exit 99. The program writes the host's
challenge back through libSystem and exits 37 only if `argv[0]` is
`/Applications/Hello.app/Contents/MacOS/Hello`, the path the guest builds from the bundle
name and `CFBundleExecutable`. `tools/h03img.py` writes the HFSX/H+ volume and the UDIF
image (no Apple tools); `tools/fixtures.py` builds the good images and 56 cases, each with
one planted fault. Nothing built is committed.

## What check.sh runs

1. fmt, clippy, unit tests, the library for `aarch64-unknown-none-softfloat`.
2. Host: every case in `vectors/h03-v0.json` returns its expected code and check (4
   accepted, 52 refused).
3. Host: the selected slice is byte-identical to `llvm-lipo -thin arm64` and to the linked
   program; 7-Zip (an independent reader) extracts the same files from the HFSX, H+ and
   multi-leaf images.
4. QEMU, through the T0 runner, same ELF twice with fresh challenges
   (`expect/h03.json`):

| Launch | Image | T0 |
|---|---|---|
| 1 | `Hello.dmg` (HFSX), slide set A | `DATA 1 1 CHALLENGE`, `EXIT 1 37` |
| 2 | `HelloHPlus.dmg` (H+), slide set B | `DATA 2 1 CHALLENGE`, `EXIT 2 37` |
| 3 | `CFBundleExecutable` = `../../../README.txt` | `FAULT 3 PKG_ESCAPE` |
| 4 | executable is a symbolic link | `FAULT 4 PKG_ESCAPE` |
| 5 | compressed chunk | `FAULT 5 PKG_UNSUPPORTED` |
| 6 | data fork checksum | `FAULT 6 PKG_CHECKSUM` |
| 7 | Info.plist with a duplicate key | `FAULT 7 PKG_PLIST` |
| 8 | x86_64 + arm64e only | `FAULT 8 PKG_NO_SLICE` |
| 9 | overlapping slices | `FAULT 9 PKG_SIZE` |

then `CLEAN 0 0`. The guest opens each image itself; a refused image never reaches C05.

5. Negative controls, each rejected by the runner for its own reason:

| Build | Rejected as |
|---|---|
| `neg-first-slice` (first arm64-family slice) | `FAULT 1 CPU_SUBTYPE`: the arm64e decoy, refused by C05 |
| `neg-mount-only` (image opened, bundle resolved, no launch) | `FAULT 1 MOUNTED`: mounting is not an app pass |
| `neg-argv0` (right slice, path outside the bundle) | `EXIT 1 84` |

## Layout

- `src/`: the library. `examples/h03inspect.rs`: host tool that prints each image's result.
- `guest/`: the QEMU kernel. It starts from `integration/dynamic/kernel` (C06) and changes
  only the store, the launch order, the negative-control features and the stack (512 KiB).
- `fixtures/`, `tools/`, `vectors/`, `expect/`: as above.

## Stubs

None. C05 (`runtime/start`) and the C06 kernel crates are used from main.

## Limits

- One image format (UDIF, uncompressed) and one filesystem family (HFS+/HFSX). APFS,
  compressed and encrypted images are refused, not read.
- Names are compared byte-exactly (no Unicode normalisation or case folding, also on H+),
  so an H+ volume whose names differ only in case or normalisation is read as written.
- The executable must fit the caller's buffer (the guest uses 512 KiB) and Info.plist 16 KiB.
- No code signature, quarantine or Gatekeeper checks; no resources beyond the executable.
- The fixture images come from this repository's own writer. 7-Zip cross-checks them, but
  no image made by Apple tools has been read, and this result cannot certify Mac parity.
