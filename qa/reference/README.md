# A09 reference capture harness

Captures reproducible reference observations of small, original POSIX probes, and
rejects any record whose stdout, stderr, exit, signal or file effects differ by a byte.
Python 3 standard library and a C compiler only. C01 owns native acceptance.

**Native status: pending.** No Mac was available. The committed evidence is a Linux
host self-test (`evidence/linux-selftest/`, `native_status: pending`, `kind: host-self-test`)
and is never Mac evidence.

## Commands

```sh
qa/reference/check.sh                                   # self-tests, positive and negative (29)
python3 -m qa.reference.harness host                    # what this host is and whether it counts as native
python3 -m qa.reference.harness capture --out OUT       # build probes, run every case twice
python3 -m qa.reference.harness compare EXPECTED OBSERVED   # record files or record directories
```

`capture` exits 1 if any case is flaky (its two runs differ); `compare` exits 1 on any
divergence, missing or extra record, and prints the first divergence per case.

## On the reference Mac (for C01)

On an authorized, untranslated Apple-silicon Mac with the Command Line Tools:

```sh
python3 -m qa.reference.harness host      # must say native_status "native"
qa/reference/check.sh
python3 -m qa.reference.harness capture --out qa/reference/out/mac
```

Keep `out/mac/bin/` (the probe executables whose SHA-256 is in each record): a guest
comparison must run those exact bytes. A rebuilt substitute is rejected by `compare`.

## Files

| Path | What |
|---|---|
| `probes/*.c` | Original probes: calls and errno (`calls`), argv/env/stdin (`io`), fork/wait PIDs (`proc`), file effects (`files`), signal exit (`signal`), timeout control (`hang`), O_SYMLINK (`symlink`). |
| `cases.json` | v0 test vector: explicit argv (argv[0] included), stdin hex, full environment, fixture files, timeout. |
| `harness.py` | Build, run, normalize, record, validate, compare. |
| `test_harness.py` | Self-tests. |
| `audit/xnu-open_symlink.json` | Dependency audit of one published XNU test. |
| `evidence/linux-selftest/` | Records, raw outputs and summary of one Linux host run. |

## How a case runs

- argv exactly as listed, executable given separately (no shell, no PATH search).
- Environment is exactly the case's `env`; nothing inherited.
- stdin is the case's bytes, then closed. stdout and stderr are captured separately, at most 1 MiB each.
- cwd is a fresh temporary directory holding only the fixtures, recorded as `$CASE_DIR`.
- New process group; on timeout the group is killed and the outcome is `timed_out`.
- File effects are the diff of the case directory before and after (created, deleted, modified, with SHA-256).
- Every case runs twice; differing normalized records mark it `flaky`.

## Record v0

One JSON file per case in `records/`; raw bytes in `raw/<case>.stdout|.stderr` and the raw
PIDs in `raw/<case>.pids.json`, kept apart from the record.

| Field | Content |
|---|---|
| `v` | `0` |
| `case_id` | from `cases.json` |
| `artifact` | probe name, executable `sha256`, `source_sha256`, `build_argv`, provenance |
| `input` | argv, stdin_hex, env, cwd, fixtures, timeout_s |
| `outcome` | `stdout_hex`, `stderr_hex` (lower-case hex, normalized), `exit` or `signal` (exactly one unless `timed_out`), `timed_out`, `file_effects` |
| `normalization` | `rules: ["pid-marker-v0"]`, labels used |
| `raw` | SHA-256 and length of the raw streams |
| `capture` | `host` (OS, arch, kernel; on Darwin also product and build version, hw model, CPU, page size, translation), `native_status` (`native` or `pending`), `kind`, tool versions |

`validate` rejects `native` unless the host fields say untranslated Darwin arm64 with
product and build versions. Host fields are read from the host (`sw_vers`, `sysctl`),
never from arguments.

### pid-marker-v0

Probes print every PID as `[pid N]`. The harness rewrites each marker by relationship:
`SELF` is the launched process, `RUNNER` its parent (the harness), `P1`, `P2`, ... other
PIDs in order of first appearance (stdout, then stderr). Equal PIDs get equal labels,
distinct PIDs distinct labels. Nothing else is rewritten.

## Published kernel test audit

`xnu tests/vfs/open_symlink.c` at tag xnu-12377.1.9 (APSL-2.0, read as data, nothing copied).
It cannot build or run outside Apple: `tests/Makefile` includes
`AppleInternal/Makefiles/darwintest/Makefile.common`, the test needs `darwintest.h` and its
runtime (not published), and it tests Darwin-only `O_SYMLINK` and `F_GETPATH`. Details in
`audit/xnu-open_symlink.json`. `probes/symlink.c` is an original black-box probe of the same
public behavior; off Darwin it reports unsupported (exit 77). Its Darwin branch has not been
compiled or run yet.

## Sources and origin

All probe and harness code is original, written for this ticket (generated with an AI
assistant, reviewed by the ticket owner). Behavior descriptions come from POSIX and the
public open(2)/fcntl(2) manual pages. No SDK, framework or external source is imported.
