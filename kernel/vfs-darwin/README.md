# kernel/vfs-darwin — K05 Darwin file-system semantics

`tirol-vfs-darwin` is a `no_std`, allocation-free layer over F01's `tirol-vfs`. It adds the
Darwin-only file-system surface programs expect:

- `getattrlist`, `fgetattrlist`, `setattrlist` and `getattrlistbulk`
- extended attributes, including `com.apple.FinderInfo`, `com.apple.ResourceFork` and
  `com.apple.quarantine`
- a case-insensitive, case-preserving namespace, chosen per volume
- normalization-insensitive, normalization-preserving names on every volume: NFC and NFD
  spellings name one entry, as on APFS
- `clonefile`
- `fcntl` F_FULLFSYNC, F_BARRIERFSYNC and F_GETPATH
- `statfs` and `fstatfs` with the Darwin record
- `/dev/fd`
- a firmlinks-free root layout (`/System`, `/Applications`, `/Users`, …)
- host shares over virtio-fs at `/Volumes/<tag>`: a FUSE client and a polled virtio-fs
  transport, with Darwin case and normalization semantics over the host's names

A guest binary runs the same scenarios on bare-metal arm64 in QEMU, reading them from an F09
virtio-blk volume.

```sh
./check.sh                 # fmt, clippy -D warnings, host tests, swap-case negative, probe syntax, guest builds
./check.sh --qemu [OUT]    # plus the QEMU guest runs, the host-share run and their negatives (default OUT build/k05-evidence)
```

The normal QEMU run (`check.py`) attaches no host mount and refuses one in its argv. Only
`check_share.py` does: it exports a fresh temporary fixture with `virtiofsd --sandbox=none
--readonly --xattr` (unprivileged, no network) and checks afterwards that the host tree is unchanged.

## Claim boundary

- **Proven here:** host tests and a QEMU guest run. Both replay `vectors/*.txt`: the ops output
  matches `vectors/tirol.out` line for line, and the case scenarios match `vectors/case-*.expect`.
- **The `swap-case` feature** swaps the two namespace modes. With it, both the host tests and the
  guest run fail on the case scenarios, which is the required negative control.
- **The `no-nfd` feature** turns normalization off. With it, both case scenarios fail at their
  first normalization line (case-ci line 14, case-cs line 13), on the host and in the guest.
- **Host shares** are proven in QEMU against a real `virtiofsd`: `vectors/share.txt` must match
  `vectors/share.expect` (hand-written). It covers case- and normalization-insensitive lookup
  over a case-sensitive host directory, reads, listing, xattrs mapped to the host's `user.`
  namespace, and EROFS on a read-only export. Two negatives must fail it: a writable export
  (line 22 succeeds instead of EROFS), and the `swap-case` guest (line 7, `hello.TXT`, is ENOENT).
- **Positive acceptance, Mac byte for byte:** `vectors/darwin.out` is `tools/attrprobe.c`'s output
  on macOS 27.2.1 (26B131), on its case-insensitive APFS volume. It is committed verbatim (88 lines,
  sha256 `71b62066…ffb41ca`) and never blessed from Tirol. The guest's `ops` output must equal it
  (`PASS mac`), and so must the host run (`tests/scenario.rs` `scenario_matches_mac`).
  `tirol.out` is the pinned Tirol output and now equals it too.
- **What the capture changed:** the first diff had 12 differing lines (43–49, 53, 55, 75). Each
  came from one of the observed behaviours listed at the top of `src/attr.rs`, and each was fixed
  in the code, not the vectors:
  - ACCESSMASK carries the S_IFMT bits.
  - BKUPTIME does not read back.
  - FNDRINFO is left out (space kept at the end) for a directory or symlink with no Finder
    info.
  - There are no PACK_INVAL placeholders for the other object kind's attributes.
  - In bulk, TOTALSIZE is the data fork only.
  - The length word is always the full length.

## Mac capture (done once; to repeat)

On the reference Mac, on its case-insensitive APFS volume:

```sh
cc -O1 -Wall -Wextra -o attrprobe tools/attrprobe.c
rm -rf /private/tmp/k05 && ./attrprobe vectors/ops.txt > darwin.out
```

Commit `darwin.out` as `vectors/darwin.out`. `check.py` then compares it with the guest output and
prints `PASS mac` or the first differing line. Any difference is reported, not pinned away.

## Layout

| Path | What |
|---|---|
| `src/fs.rs` | `DarwinFs`: the case modes (`Case::Sensitive` / `Insensitive`), path resolution, xattr calls, clonefile, fcntl, `/dev/fd` |
| `src/attr.rs` | attribute lists: `shape`, record packing, the bulk cursor, `setattrlist`, volume capabilities |
| `src/xattr.rs` | fixed-capacity xattr store, name rules, FinderInfo and ResourceFork |
| `src/fold.rs` | name equality: NFD keys, plus simple case folding on case-insensitive volumes |
| `src/nfd.rs` | canonical decomposition and ordering; `build.rs` generates the table with `tools/gen_nfd.py` from the build host's Python `unicodedata`, so no Unicode data is in Git |
| `src/statfs.rs` | the 2168-byte `struct statfs` (64-bit inode layout), `f_fssubtype` by case mode |
| `src/layout.rs` | `populate`: the root layout |
| `src/script.rs`, `src/run.rs` | the scenario interpreter shared by the tests and the guest |
| `src/guest.rs`, `src/main.rs`, `src/entry.S`, `link.ld`, `build.rs` | the QEMU guest (adapted from F09's harness) |
| `src/fuse.rs` | FUSE 7.31 request and reply layouts and a `Client` over any `Transport` |
| `src/virtiofs.rs` | the polled virtio-fs transport (device 26, request queue 1) over F09's MMIO registers |
| `src/share.rs` | `Share`: `/Volumes/<tag>` paths, the case/NFD lookup fallback, xattr name mapping; the `share` scenario |
| `check_share.py` | the opt-in host-share run: fixture, `virtiofsd`, QEMU with `vhost-user-fs-device`, grading |
| `check.py` | stages the scenarios on a TWV1 volume, runs QEMU and grades the serial output |
| `tools/attrprobe.c` | the Mac-side probe; `tools/shim/darwin.h` holds original stand-ins used only for the Linux syntax check |
| `vectors/` | scenarios, expectations and `tirol.out` |
| `evidence/` | serial output and `results.json` (input hashes, QEMU argv) from the last `check.sh --qemu` |

## API (for the BSD syscall layer)

- **Setup:** `DarwinFs::new(Case, VolInfo)` (const) → `new_proc()` → `DProc`. `populate()` builds the layout.
- **Attributes:** `getattrlist` / `fgetattrlist` and `getattrlistbulk(fd, &AttrList, buf, opts)`;
  the bulk cursor lives in the open directory. `setattrlist` handles times, FinderInfo, flags,
  owner and mode.
- **Extended attributes:** `getxattr`, `fgetxattr`, `setxattr`, `fsetxattr`, `removexattr` and
  `listxattr`. They accept XATTR_NOFOLLOW, XATTR_CREATE and XATTR_REPLACE, and a position for
  ResourceFork.
- **Other calls:** `clonefile(src, dst, flags)`, `fcntl` and `getpath`, and `statfs` / `fstatfs`
  (record bytes).
- **Passed through to F01:** `pathconf`, plus the F01 calls (`open`, `stat`, `rename`, …).
- **Host shares:** `Share::mount(transport, tag, Case)`, then `resolve`, `stat`, `read_file`,
  `list`, `getxattr`, `setxattr`, `listxattr`, `create` and `mkdir` on `/Volumes/<tag>/…` paths.
- **Errors:** `Error::Errno` (positive Darwin errno), or `Error::Unsupported(what)`. For the
  latter, print `T0 UNSUPPORTED <launch> <what>` and return ENOSYS; it is never a success.

## Stubs

- **clonefile of a directory** returns `Unsupported("clonefile_dir")` and traps as T0 UNSUPPORTED.
  `vectors/unsup.txt` proves the trap.
- **Host shares, not yet done:**
  - The BSD calls do not route through `/Volumes/<tag>` into `Share`; it has its own API.
  - No attribute lists or `statfs` record on shares.
  - No file writes, only create, mkdir and setxattr.
  - Symlinks on a share are not followed.
  - `..` above the share root traps as `share_dotdot_root`.
  - FORGET is never sent, so the daemon keeps every inode until power-off.
- **No syscall wiring:** nothing in the BSD layer calls this crate yet.

## Different from the reference Mac (known or expected)

- **Unicode version:** names compare by the build host's Unicode canonical decomposition
  (15.0 here). APFS ships its
  own (older) tables, so characters added since then may compare differently. Case folding
  covers ASCII, Latin-1, Latin Extended-A, Greek and Cyrillic only. That case-sensitive APFS is
  normalization-insensitive too is from public documentation, not observed (the reference Mac's
  volume is case-insensitive).

- **Host shares:** Darwin xattr `N` is host `user.N`; host attributes outside `user.` are not
  shown. Modes, owners and times are the host's. A case-insensitive lookup that is not an exact
  match scans the directory, and the first equal spelling wins if the host holds several.

- **`F_GETPATH_NOFIRMLINK`** equals `F_GETPATH`. There are no firmlinks and no
  `/System/Volumes/Data`.
- **`statfs`:** `f_fstypename` is `tirolfs`. The probe compares only `f_bsize` and whether the
  volume is local, since the counts and names are the host's.
- **Times:** `ATTR_CMN_ACCTIME` is not requested in the scenarios, because the Mac updates it on
  read.
- **Risk:** newer macOS can add `com.apple.provenance` to files a tool creates. If it shows up in
  the capture, it is reported as a difference.
- **Written from knowledge, not observed:** the scenario does not request `ATTR_CMN_SCRIPT` (0x7E)
  or read times after clonefile. The capture confirmed 8-byte bulk alignment, the ERANGE cases,
  FULLPATH through `/private/tmp`, and ERANGE for a wrong-size FinderInfo.
- **Masking caveat:** with FSOPT_PACK_INVAL_ATTRS the masker in `src/script.rs` and
  `tools/attrprobe.c` walks the requested dir and file groups, though the Mac packs only the
  returned ones. No scenario line masks a field in those groups, so nothing differs. It is left
  as is so the probe stays the one that made the capture.
- **Backup time:** a set BKUPTIME reads back as 0 here. On the Mac it reads back outside the
  fixture's time band and is masked, so the exact Mac value is not observed.

## Evidence (last run, `./check.sh --qemu`)

```
PASS boot rc=0 clean power-off
PASS stack untouched=193024
PASS ops 88 lines = tirol.out
PASS case-ci 17 lines = case-ci.expect
PASS case-cs 16 lines = case-cs.expect
PASS unsup 3 lines = unsup.expect
PASS t0-unsupported clonefile_dir
PASS mac ops output vs vectors/darwin.out
```

Swap-case negative (the same run, `--features swap-case`):

```
FAIL ops first difference: got '59 err ENOENT' want '59 ok same'
FAIL case-ci first difference: got '4 err ENOENT' want '4 ok'
FAIL case-cs first difference: got '4 ok' want '4 err ENOENT'
FAIL mac ops output vs vectors/darwin.out
```

No-NFD negative (`--features no-nfd`):

```
FAIL case-ci first difference: got '14 err ENOENT' want '14 ok same'
FAIL case-cs first difference: got '13 err ENOENT' want '13 ok same'
```

Host share (`check_share.py`, read-only `virtiofsd` export, tag `host`):

```
PASS share-boot rc=0 clean power-off
PASS share 21 lines = share.expect
PASS share-host-untouched 4 paths
```

Share negatives: a writable export, and the swap-case guest.

```
FAIL share first difference: got '22 ok' want '22 err EROFS'
FAIL share first difference: got '7 err ENOENT' want '7 ok hello\\x20from\\x20the\\x20host\\x0a'
```

On the host, `case_insensitive_volume` and `case_sensitive_volume` both FAILED under each
negative feature.

Input hashes are in `evidence/results.json`; the guest's full serial output is in
`evidence/serial.txt`; the share run's are `evidence/results-share.json` and
`evidence/serial-share.txt`.
