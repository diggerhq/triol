# L05 Darwin libc (`libsystem_c.dylib`)

Tirol's libc is Darling's fork of Apple Libc-1752.120.2 (the I04 choice,
PR #191), built as an arm64 Mach-O `libsystem_c.dylib`. Upstream source is
never committed: `build.sh` brings it in through the I01 import pipeline at a
pinned commit, adds Tirol's overlay and builds it with Darling's CMake.

```sh
runtime/libc/check.sh          # offline: tests, negative controls, committed evidence (CI)
L05_FETCH=1 runtime/libc/check.sh   # + re-import from GitHub and compare the lock
runtime/libc/build.sh          # full build + grading; git, python3, podman; ~20 min
```

## Layout

| Path | What |
|---|---|
| `import/darling-libc.json` | I01 spec: darlinghq/darling-Libc `e3e74289` (the commit darling `2e20fd3` pins), excludes, per-file licence overrides, licence texts |
| `import/darling-libc.lock` | pinned result: 2586 files, licence counts, tree sha256 |
| `overlay/` | 14 Tirol-original files replacing the Libc files the import excludes (they carry the APPLE_OSREFERENCE header A11 denies) |
| `patches/apply.sh` | one build-time edit to Darling's top `CMakeLists.txt` (skip the SDK-wide header check the core component cannot satisfy) |
| `darling-submodules.txt` | the 61 Darling submodules the core arm64 build needs; each is checked against I02's `submodules.lock` |
| `Containerfile` | debian:trixie + LLVM 19 build image |
| `tools/grade.sh` | grades headers and exports with the L05-2 oracle (`runtime/libc-abi`), plus the swapped-`stat` negative control |
| `tools/abi.py` | binary checks on the dylib: `__stdinp/__stdoutp/__stderrp` = `__sF` + 0/152/304, no `$UNIX2003/$INODE64`, xlocale and printf-domain exports, corpus demand |
| `evidence/` | last full `build.sh` run: `grade.txt` (summary), L05-2 check output and observed facts for the build's headers and the swapped-`stat` control, `abi.txt/json`, `import.json`, dylib sha256s. The raw export list is not committed: some libsystem_c export names contain an A11 forbidden marker string |

## Darwin ABI, as built

- **FILE**: `struct __sFILE` is 152 bytes; `__stdinp`, `__stdoutp`, `__stderrp`
  point at `__sF[0..2]` in the built image (read from the binary).
- **struct stat / dirent / tm / fd_set / locale_t**: all L05-2 layout facts pass
  against the headers the build installs (see `evidence/grade.txt`).
- **Symbol variants**: arm64 has no `$UNIX2003` or `$INODE64` variants (none
  exported, none in the app corpus). `$DARWIN_EXTSN` variants are exported
  (`fopen`, `fdopen`, `popen`, `realpath`, `getgroups`, `reallocarray`; `syslog`
  lives in `libsystem_asl`), `$NOCANCEL` variants too.
- **xlocale**: `newlocale`/`uselocale`/`*_l` exported.
- **`%@` hook for CoreFoundation**: Libc's printf-domain API
  (`new_printf_domain`, `register_printf_domain_function`,
  `register_printf_domain_render_std`, `xprintf` family) is exported; CF
  registers its `%@` renderer there.

## Not yet

Running code against this libc in the Tirol guest needs dyld (L02), the
sibling libSystem dylibs (L04 kernel, L06 pthread, L07 malloc, L11 info…) and
a syscall surface beyond C05's exit/write/getpid; none of that is on main.
So G3 CLIs and the C01 probe have not run against it, and there is no Mac
comparison (no Mac in this lane). See the PR's Stubs section.
