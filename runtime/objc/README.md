# R01: Objective-C runtime (objc4-951.7) for Tirol

`libobjc.A.dylib` built from Apple's objc4-951.7 (APSL-2.0, imported by I01 under `upstream/`) plus an original Tirol port layer. arm64, not arm64e.

## Layout

| Path | What |
|---|---|
| `import/objc4.json` | I01 import spec (pinned commit `ebfe77e6…`, excludes, licence overrides). |
| `upstream/` | I01 output: 101 objc4 files, `APPLE_LICENSE`, `NOTICE`, `PROVENANCE.json`. Never edited. |
| `port/include/` | Original shim headers: the Darwin interface facts objc4 needs to compile (mach-o, mach, os/lock, pthread TSD, ptrauth, libkern…). |
| `port/libcxx/__config_site` | libc++ configuration for the host libc++ headers (19 and 21 layouts). |
| `port/src/` | Port code linked into the dylib, with hidden glue symbols: `dyld_glue.c`, `lock.c`, `platform.c`, `unsupported.c`. |
| `tools/build.py` | Compiles 33 objc4 sources + 5 port sources (three objc4 files through wrappers, see below), links with ld64.lld, writes `build/imports.json` and `build/exports.txt`. |
| `tools/inspect.py` | Checks MH_DYLIB, arm64 cpusubtype 0, install name, `vectors/required-exports.txt`, hidden port symbols, imports per owner vs `vectors/imports.json`, no `_dlopen`/`_dlsym`, block-trampoline page layout inside `__TEXT`. |
| `tests/tagged/` | Tagged-pointer probe: runs objc4's own encoder with the table and obfuscator read from the built dylib. |
| `tests/port/` | Port glue tests (aarch64-linux under qemu-aarch64) against real Mach-O fixtures. |
| `tests/stubs/` | Stand-ins for L02, L06 and L09 (see Stubs). |

## Commands

```sh
runtime/objc/check.sh                                    # everything; exit 0 = pass
R01_NCSA_CACHE=/dir runtime/objc/check.sh               # offline, llvm-*.h already in /dir
python3 -I runtime/objc/tools/build.py [--out D] [--clang C] [--ld L] [--libcxx DIR] [--resource-dir DIR]
python3 -I runtime/objc/tests/tagged/run.py build/libobjc.A.dylib [--swap 2,3]
python3 -I runtime/objc/tests/port/run.py build/libobjc.A.dylib --negative
```

Needs python3, clang, ld64.lld, ld.lld, llvm-nm, libc++ headers (19 or 21 tested) and qemu-aarch64. Build products stay in `build/` (ignored).

## How the port answers objc4's platform needs

- **dyld.** L02 exports only the old `_dyld_objc_notify_register`. objc4-951 registers through `_dyld_objc_register_callbacks` v4 and calls about 20 more dyld SPIs. `dyld_glue.c` adapts v4 onto L02's notifier, walks load commands itself for sections, UUID, platform and SDK checks, and answers every shared-cache query with "none". Version sets other than the two objc4 uses trap.
- **Locks and TSD.** `os_unfair_lock_*` come from L06. `lock.c` adds `lock_with_options`, the owner assertions and `os_unfair_recursive_lock_*` (absent from L06) on the same lock word; TSD slot 3 (thread port) identifies the owner.
- **Unsupported.** Anything Tirol cannot honour calls `tirol_objc_unsupported("objc_<what>")`: `abort_with_payload` (syscall 521), reason namespace 11, code `0x7f`, then a trap loop.
- **Isa.** Non-pointer isa with `ISA_MASK 0x0000000ffffffff8` needs every object below `0xFC0000000` (about 63 GiB). The port sets `MACH_VM_MAX_ADDRESS` to that; the kernel and loader must keep user VA under it.
- **LLVM ADT headers.** objc4's `runtime/llvm-*.h` are NCSA, not on the A11 allowlist, so they are not imported. `build.py` fetches them at the pinned commit from raw.githubusercontent.com into `build/adt` and checks each sha256.

## Stubs

Test-only, never linked into the dylib:

- `tests/stubs/dyld/dyld_stub.c`: L02 `_dyld_objc_notify_register` and `_dyld_get_prog_image_header`.
- `tests/stubs/libpthread/lock_stub.c`: L06 `os_unfair_lock_*` (single thread, same word layout) and the thread-port seam.
- `tests/stubs/blocks/include/Block.h`, `Block_private.h`: L09 headers.

## Status

- Pass: build (LLVM 21.1.8 and 19.1.7), inspection, tagged probe and its swapped-slot negative, port tests and their three negatives.
- Blocked: the guest run of a Mac-built ObjC tool. It needs merged L02/L06, malloc (L07), libc, libc++abi/libunwind, and a Mac reference capture.
- Pending: `vectors/tagged.expected` comes from the arm64 macOS layout with the obfuscator off, not from a Mac capture.

## Object and image registration exports

[N01-3-4-1](../../first-wave/next/N01-3-4-1.md) claimed on `worker/N01-3-4-1`.
The imported Object declaration lacks explicit default visibility. Only
`Object.mm` gets `-fvisibility=default`. The linker hides its isa offset.
Inspection checks the actual external definitions against `exports.txt`,
requires both Object records in `__objc_data` and rejects the private offset.

To reproduce the missing-metaclass control after `check.sh`, run from
`runtime/objc`. Inspection must exit 1 naming `_OBJC_METACLASS_$_Object`.

```sh
cat >build/hide-meta <<'EOF'
#!/bin/sh
exec ld64.lld "$@" -unexported_symbol '_OBJC_METACLASS_$_Object'
EOF
chmod +x build/hide-meta
python3 -I tools/build.py --ncsa-cache build/adt --ld build/hide-meta --out build/negative
python3 -I tools/inspect.py build/negative
```

## Wrappers

Upstream stays pristine; three objc4 files compile through original wrappers in `port/src`:

- `image_exports.mm` gives the existing `_objc_map_images` and `_objc_load_image` implementations in `objc-runtime-new.mm` default visibility using their declared types. All other visibility settings in that unit stay unchanged.
- `retain_release_helpers.S` includes `retain-release-helpers-arm64.s` with `ISA_MASK_NOSIG` set to the arm64 (non-e) `ISA_MASK` `0x0000000ffffffff8`; upstream's value is the arm64e mask. Test: `tests/port` `retain_release`, with a negative that patches the arm64e mask back.
- `block_trampolines.mm` includes `objc-block-trampolines.mm` with dlopen/dlsym/image/segment lookups routed to `trampolines.c`, which serves the trampolines linked into libobjc itself. Tests: `trampoline`, plus a negative laid out from the whole `__TEXT`.
