# L13: copyfile, removefile and ditto-style helpers

`tirol-copyfile` is the part of Tirol's libSystem that copies files with their metadata:
`copyfile(3)` / `fcopyfile(3)`, `removefile(3)`, AppleDouble packing (`._name` files) and the
archive-free ditto helpers Foundation needs. Original Rust, `no_std` + `alloc`, no external crates.

Every file-system call goes through the `Sys` trait (`src/sys.rs`), the slice of libSystem
these routines use. The `k05` feature (default) implements it over K05's
`kernel/vfs-darwin`, so the host tests run on Tirol's own Darwin VFS. The C ABI exports and
the guest build wait for L05 (`runtime/libc/`, not on main); see "Children".

| Path | What |
|---|---|
| `src/copy.rs` | `copyfile`, `fcopyfile`, recursive copy, clone, PACK/UNPACK, CHECK, MOVE, callbacks |
| `src/remove.rs` | `removefile` with confirm/status/error callbacks |
| `src/appledouble.rs` | the AppleDouble layout: `pack`, `unpack` (pure) |
| `src/ditto.rs` | `ditto`, `sequester` / `unsequester` (`__MACOSX/._name`) |
| `src/k05.rs` | `Sys` over K05 |
| `tests/copyfile.rs` | host tests over K05 |
| `vectors/pack.json` | machine-readable vector: the fixture and the exact PACK bytes |
| `vectors/tirol.out` | `probe_lines` output on Tirol, line format of `tools/probe.c` |
| `tools/vector.py` | independent second implementation of the layout; writes `vectors/pack.json` |
| `tools/probe.c` | reference probe for the Mac (system headers only) |

## Check

```sh
runtime/copyfile/check.sh            # fmt, clippy, vector, tests, negative controls, probe syntax
```

- Positive: `pack_matches_vector` — PACK of the fixture (data, four xattrs one of them empty,
  FinderInfo, a 300-byte resource fork) equals `vectors/pack.json` byte for byte;
  `copy_all_carries_data_xattrs_and_resource_fork` — the copy has the same data and xattrs and
  packs to the same bytes.
- Negative: `excl_onto_existing_fails_eexist` — `COPYFILE_EXCL` onto an existing file fails
  `EEXIST` and leaves it untouched.
- Negative controls, built by check.sh, which must fail: feature `no-excl` (EXCL ignored)
  fails the EEXIST test; feature `no-sort` (xattrs packed in listing order) fails the vector.

## Mac comparison (pending)

On the reference Mac: `cc -O1 -Wall -Wextra -o probe tools/probe.c && ./probe /private/tmp/l13 > darwin.out`,
then `diff darwin.out vectors/tirol.out`. The `pack` line must also equal `expect.hex` in
`vectors/pack.json`. No capture exists yet; the vector comes from the layout as read, not from a Mac.

## Stubs and divergences

- ACLs: no ACL store exists on K05, so the source never has an ACL (`COPYFILE_ACL` copies
  nothing, CHECK never reports ACL for one). UNPACK of a non-empty `com.apple.acl.text` entry
  returns `Unsupported("copyfile_unpack_acl")` after restoring the rest.
- `REMOVEFILE_SECURE_*`: `Unsupported("removefile_secure")`, nothing removed.
- Quarantine is carried as the raw `com.apple.quarantine` value (copyfile re-serialises it
  through libquarantine).
- A callback's `COPYFILE_QUIT` always ends with `ECANCELED` (copyfile sometimes returns -1 with
  errno 0). `removefile_cancel` is not provided.
- `COPYFILE_DATA_SPARSE` copies like `COPYFILE_DATA`. `NOCACHE`, `VERBOSE`, `RUN_IN_PLACE`,
  `PRESERVE_DST_TRACKED`, `REMOVEFILE_CROSS_MOUNT`, `ALLOW_LONG_PATHS`, `CLEAR_PURGEABLE` and
  `SYSTEM_DISCARDED` are accepted and ignored. No umask, no EACCES chmod-and-retry, no
  root-only flag clearing in removefile.
- Recursive copy and removefile follow fts order on K05's creation-order listings.

## Children

- L13-1: C ABI exports (`copyfile`, `fcopyfile`, `copyfile_state_*`, `removefile`,
  `removefile_state_*`) and the guest build, with `Sys` over L05, once L05 is on main; T0
  UNSUPPORTED lines from `Sys::unsupported`.
- L13-2: reference capture with `tools/probe.c` and grading of the guest run against it.
