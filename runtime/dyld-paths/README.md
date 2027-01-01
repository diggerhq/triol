# runtime/dyld-paths — dyld image search paths (L02-2)

A pure, `no_std` resolver for where dyld finds each image of a process: the main executable's
dependency closure at launch, and later `dlopen` calls. Parent ticket L02 (`runtime/dyld`) consumes
it; it does no I/O itself. The caller supplies a `Store` (path → file bytes' `ImageInfo`, symlink
or directory) and gets back the ordered image list, one `Link` per load command, or a
Mac-equivalent error.

```rust
let mut s = tirol_dyld_paths::launch(&store, Profile::macos_cli(), &env, "/Applications/Demo.app/Contents/MacOS/Demo")?;
for img in &s.images { /* img.path, img.real, img.origin, img.info */ }
let plugin = s.dlopen(0, "@executable_path/../PlugIns/P.bundle/Contents/MacOS/P")?;
```

`macho::read_image(bytes)` turns a file into the `ImageInfo` the resolver needs (`LC_ID_DYLIB`,
`LC_LOAD_DYLIB`/`WEAK`/`REEXPORT`/`UPWARD`/`LAZY_LOAD`, `LC_RPATH`; thin arm64 or a fat file's
arm64 slice). It never panics and maps bad files to the kinds dyld reports (`wrong_arch`,
`not_macho`, `malformed`).

## What it implements

For each dependency path, first hit wins:

1. An already-loaded image with that install name or real path (the compatibility check still runs).
2. `DYLD_FRAMEWORK_PATH` + the framework partial path (`Kit.framework/Versions/A/Kit`).
3. `LD_LIBRARY_PATH` (dlopen of a bare leaf name only), then `DYLD_LIBRARY_PATH` + leaf.
4. The path itself: `@executable_path` (main's real directory), `@loader_path` (requester's real
   directory), `@rpath` (each `LC_RPATH` of the requester, then of the image that loaded it, up
   to main; for dlopen the chain is new image, caller, main), absolute, or relative to the
   profile's cwd. `@loader_path`/`@executable_path` inside an `LC_RPATH` expand relative to the
   image that carries it.
5. Fallbacks: `DYLD_FALLBACK_FRAMEWORK_PATH` for framework paths, then
   `DYLD_FALLBACK_LIBRARY_PATH` by leaf; the defaults `/Library/Frameworks:/System/Library/Frameworks`
   and `/usr/local/lib:/usr/lib` apply when the variable is unset.

`DYLD_IMAGE_SUFFIX` is tried before each candidate. Versioned framework symlinks resolve to one
image. Candidates that exist but cannot load are skipped and reported. The closure loads all
direct dependencies of an image before recursing depth-first. Weak dependencies may be absent;
bundles and executables cannot be dependencies.

A profile says which `DYLD_*` variables are honoured: `macos_cli` (all of the above, relative
paths allowed) or `restricted` (none, no relative paths). `DYLD_INSERT_LIBRARIES` is never
honoured here (reported as ignored).

Error classes (Display text mimics dyld's messages):

| class | when |
|---|---|
| `library_not_loaded` | no candidate loaded; carries the tried list (`no such file`, `mach-o file, but is an incompatible architecture`, …) or `no LC_RPATH's found`; dlopen form too |
| `incompatible_library_version` | the provider's compatibility version is below what the client recorded |
| `bad_main`, `bad_caller`, `too_many_images`, `too_many_candidates` | guards |

A failed `dlopen` removes every image it added.

## Evidence

`./check.sh` runs everything (needs rustup 1.90.0 with rustfmt and
`aarch64-unknown-none-softfloat`, python3, clang, ld64.lld, llvm-objdump; LLVM 19 tested):

- `tests/vectors.rs` over `vectors/v0.json` (33 load-chain cases: app, framework under
  `@rpath`, plugin, umbrella, `DYLD_*`, fallbacks, suffix, cycles, limits, errors with exact
  text). Regenerate with `python3 -I vectors/gen.py > vectors/v0.json`.
- `tests/macho.rs`: synthetic images parse as built; every truncation and byte flip of a thin
  and a fat image is handled without panic.
- `cargo check --target aarch64-unknown-none-softfloat`: the library builds for the guest.
- `fixtures/build.sh` + `check.py`: real arm64 Mach-O images (an app bundle with an `@rpath`
  framework, an umbrella re-exporting a sub-framework via `@loader_path`, a versioned
  framework, a plugin bundle) built with clang + ld64.lld. The reader must agree with
  llvm-objdump on every load command, the good tree must resolve to `fixtures/expect.json`, and
  the `neg` tree (libv with compatibility 1.0 where 2.0 is required) must fail with
  `incompatible_library_version`.
- Negative control: `check.sh` removes the compatibility check in a copy of the crate and
  requires the vector suite to fail (it fails `compat_version_too_low` and
  `compat_version_checked_on_reuse`) and the `neg` tree to load.

`target/debug/dpaths --root DIR --main /abs [--profile restricted] [--cwd D] [--env K=V]...
[--dlopen CALLER_REAL=PATH]... [--info /abs]...` resolves a directory tree and prints JSON lines.

## Limits

- No vector has been recorded on a Mac: every case is `source: documented`, from the public
  dyld(1)/dlopen(3) behaviour. A Mac run of the same chains is the pending comparison.
  Points most likely to differ: whether fallbacks apply to `@rpath` paths, which path string
  (as written vs real) dyld reports, closure order across re-exports, the check of weak
  dependencies' versions, and exact message wording.
- ld64.lld writes a re-exported dylib as both `LC_LOAD_DYLIB` and `LC_REEXPORT_DYLIB`; the reader
  lists both and the second resolves by reuse.
- Not modelled: the shared cache, `DYLD_INSERT_LIBRARIES`, `DYLD_VERSIONED_*`, `@rpath` in the
  main executable's own install name, code-signing and platform checks, symbol binding.
