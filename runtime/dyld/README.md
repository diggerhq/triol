# runtime/dyld — L02 guest dyld

An original dynamic loader that runs in the guest at EL0 as `/usr/lib/dyld`. The kernel
(here: a test-double kernel under QEMU) maps only dyld, a read-only image store and a
handoff page, then enters `__dyld_start`; dyld does all mapping (via `mmap`/`mprotect`),
linking, initialisers and the call to `main`.

```
runtime/dyld/check.sh             # build + 14 QEMU cases + 3 comparisons + 10 mutants
L02_SKIP_MUTANTS=1 runtime/dyld/check.sh
python3 runtime/dyld/tools/run.py --out /tmp/l02 [--only REGEX] [--write-vectors]
```

Needs clang/lld/llvm 21 and `qemu-system-aarch64`; a full run takes seconds.

## What it does

- Mach-O arm64 (MH_EXECUTE, MH_DYLIB, MH_BUNDLE), PIE only, 16 KiB pages, segments mapped
  into an arena with guard pages, W^X enforced by the kernel.
- Fixups: LC_DYLD_CHAINED_FIXUPS (DYLD_CHAINED_PTR_64 = 2 and PTR_64_OFFSET = 6, uncompressed
  imports) and classic dyld info (rebase, bind, weak bind, lazy bind opcodes).
- Symbols: export tries, re-exports (umbrella frameworks and renamed re-exports), two-level
  ordinals, self/main/flat ordinals, flat-namespace lookup for images without MH_TWOLEVEL,
  resolver stubs, absolute symbols, weak-def coalescing, weak imports (null when absent).
- Lazy binding: eager by default; with handoff flag bit 0 lazy pointers stay on the stub
  helper and bind on first call through `dyld_stub_binder`. Every lazy symbol is still
  resolved at load, so a missing symbol fails at launch, not at first call.
- Paths: @rpath (requesting image, its loaders, then the main executable), @loader_path,
  @executable_path; `tried:` lists in the macOS form.
- Interposing (`__DATA,__interpose`), applied to every image but the interposer.
- dlopen/dlsym/dlclose/dlerror/dladdr, RTLD_NOLOAD/GLOBAL/LOCAL/NODELETE/FIRST, RTLD_DEFAULT/
  NEXT/SELF/MAIN_ONLY; refcounted unload with munmap; images carrying ObjC image info are
  never unloaded (as on macOS).
- `_dyld_image_count`, `_dyld_get_image_header/_vmaddr_slide/_name`, `_dyld_get_prog_image_header`,
  `dyld_image_header_containing_address`, `dyld_image_path_containing_address`,
  `_dyld_register_func_for_add_image/remove_image`, `_dyld_objc_notify_register`,
  `_NSGetExecutablePath` (the full list is `guest/exports.txt`; anything else is an
  undefined symbol at link time, i.e. "Symbol not found" at load).
- Thread-local variables through L01's `runtime/tlv` guest runtime (`_tirol_tlv_register`).
- No launch closure and no dyld_info: everything is computed from the store at launch.
- Errors: `Library not loaded`, `Symbol not found` (with Referenced from / Expected in),
  malformed-image messages, all ending in `abort_with_payload` (namespace 6, dyld codes 1/4/7).
  Anything not implemented aborts with code 0x7f and the payload `dyld_<what>`, which the
  driver reports as `T0 UNSUPPORTED`.

## Interfaces

- Store `TST0`: header (magic 0x30545354, version 0, count, total) + 32-byte entries
  (path offset/length, kind 1 exec / 2 dylib / 3 interpreter, data offset/length).
- Handoff `TDH0` (72 bytes): magic, version 0, header size, total, flags (bit 0 lazy), page
  size, store va/size, arena base/size, main path offset/length, dyld's mach header. Entry:
  x0 = handoff, sp = argc, argv, 0, envp, 0, apple, 0.
- Syscalls (svc #0x80, x16, carry = error): exit 1, write 4, getpid 20, munmap 73,
  mprotect 74, mmap 197 (MAP_PRIVATE|MAP_FIXED|MAP_ANON), abort_with_payload 521. The
  fixtures additionally use harness-only 0x7f01 (frames in use) to prove dlclose frees memory.

## Tests

`fixtures/build.sh` builds a Demo.app twice (chained fixups and classic dyld info); `run.py`
also rewrites the chained build to format 6 (`tools/chain64offset.py`) because lld emits
format 2 and Apple's ld64 emits 6. The app: `Umbrella.framework` under @rpath re-exporting
`Inner.framework`, an interposing dylib, a weak import from a missing library, a TLV, a
flat-namespace plugin bundle with its own dependency (dlopen/dlclose twice, frames back to
baseline), a bundle whose dependency is missing (dlerror, full rollback), an ObjC bundle that
stays and whose dependency's @rpath dependency is found only through the bundle's bare
`@loader_path` rpath, a later strong definition beating the app's weak one, a rebased
pointer in the program, notifiers and the dlerror forms.
Negatives: a re-exported symbol missing at load (eager, and lazy mode), a symbol only called
through a lazy stub missing (eager, and lazy mode: still fails at load), a missing framework,
an arm64e image (T0 UNSUPPORTED), a truncated image, a bad handoff version.
`tools/mutants.py` breaks one behaviour at a time (interposing, re-export search, lazy
check, weak coalescing, unmap, rpath chain, bare @loader_path, dlopen rollback, format 6,
NOLOAD refcount) and requires each to make the run fail.

## Limits and unknowns

- No Mac reference run yet: transcripts are graded against `vectors/v0.json` written from
  this implementation, with message forms from recollection of macOS 14. Pending: path
  normalisation in `tried:` lists, duplicate `tried:` entries, whether dyld appears in
  `_dyld_image_count`, and which image is named as "Referenced from" when an interposer
  imports the missing symbol (ours: the interposer, because interposers are fixed up first).
- Unsupported (T0, `dyld_<what>`): arm64e, chained pointer formats other than 2/6,
  compressed chained symbol names, multi-start chained pages, threaded binds, TLV exports,
  LC_LAZY_LOAD_DYLIB, LC_UNIXTHREAD, encrypted images, LC_DYLD_ENVIRONMENT, unknown load
  commands, relocation-only images, fixed limits (images, segments, dylibs, rpaths,
  imports, interposes). Not implemented at all: code signature checks, a shared cache,
  DYLD_* environment variables, `dlopen_preflight`.
- The harness kernel is a test double for kernel exec/mmap; the fixture libSystem is a few
  syscall wrappers plus L01's TLV runtime, not Apple's.
