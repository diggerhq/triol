# runtime/languages: F08, language toolchain runtime (Go)

**Status: discovery. No guest run yet; no language-wide claim.** This pins one real Go CLI, lists
exactly what it asks of the guest, and routes every gap to an owner. It implements no TLS or Go
startup code: the evidence below shows that those belong in libpthread/libSystem and the kernel,
not in this path.

## Subject

`cmd/gofmt` from the official **go1.27.4** release, unmodified, built for darwin/arm64 with
`CGO_ENABLED=0 -trimpath -buildvcs=false` (`go/build.sh`). Go's own linker writes the Mach-O, so
no Apple SDK is involved. The build is reproducible: `go/gofmt.pin.json` pins
`subject.sha256 = c12f60a5…b557b10b`.

Why Go and not Rust: the E01 corpus (`research/v2-targets`) has no Go or Rust CLI, since all
27 apps are Swift. A darwin Rust binary needs a libSystem to link against (Apple SDK stubs, not
cleared by A11), but a Go binary does not.

## Commands

```sh
runtime/languages/check.sh                          # build, pin, inspect, plan, oracle, negatives
python3 -I tools/check.py --out build --write       # re-pin after a deliberate change (review the diff)
python3 -I tools/gofacts.py BIN --routes go/routes.json --c04 ../libsystem/src/libsystem.S
```

Needs python3, curl/tar (downloads the pinned Go archive unless go1.27.4 is on PATH), cargo
(Rust 1.90.0, builds A12's `tplan` read-only from `runtime/plan`), and LLVM 19 `llvm-objdump`.

## What the binary needs (pinned in `go/gofmt.report.json`)

| Surface | Observed | Tirol today | Route |
|---|---|---|---|
| Namespace | **flat**: no `MH_TWOLEVEL`; 68 binds, all with ordinal 1 | A12 plans flat binds as load-order lookups (F08-1); runtime lookup is L02's | F08-2 → L02 |
| Segments | `__DWARF` is file-only: `vmsize 0`, `filesize 0x127ca8`, prot `---` | A12 accepts it as file-only, never mapped (F08-1) | C05 must not map a `vmsize 0` segment |
| Fixups | classic dyld-info opcodes, 12926 rebases, no lazy/weak binds, no chained fixups | supported by A12 | — |
| Entry | `LC_MAIN`, `/usr/lib/dyld`, `LC_BUILD_VERSION` macos 13.0 / sdk 26.2, linker-signed ad hoc | — | — |
| Dylibs | libSystem.B, libresolv.9 (linked, **no** binds) | libresolv absent from the guest store | must resolve or be ignored as unused, under F08-2 |
| Raw syscalls | **none** (`svc` count 0): everything goes through libSystem | — | — |
| Imports | 68: 4 in C04 (`_write _getpid __exit ___error`), 64 routed to R1–R10 (`go/routes.json`), 0 unrouted | — | see routes |
| TLS | see below | conflicts with C04 | F08-3, F08-4 |
| EL0 sysregs | `mrs` TPIDRRO_EL0, CNTVCT_EL0, CNTFRQ_EL0, DCZID_EL0, DIT, FPSR, NZCV; `msr` DIT, FPSR, NZCV | not checked | F08-4 |

### Go's TLS contract (from the disassembly, `code.go_tls`)

`runtime.rt0_go` reads `TPIDRRO_EL0 & ~7` and passes it to `runtime.tlsinit`. That function calls
`pthread_key_create`, then `pthread_setspecific(key, 0x00c476c475c47957)`, then scans **512
words** from that base for the magic. It keeps the byte offset in `runtime.tls_g`, or aborts.
From then on `load_g`/`save_g` do `ldr/str x28, [TPIDRRO_EL0 & ~7, tls_g]`. So on every thread
the guest needs:

1. `TPIDRRO_EL0` nonzero, pointing at a word array of at least 4 KiB that the thread can write.
2. A `pthread_setspecific(k, v)` that stores `v` at word `k` of that array, with the same `k` on
   every thread.

C04 today leaves `TPIDRRO_EL0 = 0` on the initial thread and uses word 1 for `errno`. The two
layouts can coexist if keys start at word 2 or later, but this is a contract change for the
coordinator (F08-3).

## Results

| Column | Case | Result |
|---|---|---|
| Host oracle (same source, built for the check host) | `gofmt ok.go` | exit 0, formatted output pinned |
| Host oracle | `gofmt bad.go` (error case) | exit 2, `bad.go:4:9: unexpected comma; expecting ]` |
| Mac | both | **pending**: `reference/gofmt.mac.json` is a stub for the coordinator or A09 |
| Guest | both | **blocked**. Since F08-1, `tplan --survey` finds nothing unsupported and the first divergence with gofmt alone in the store is `fail missing_dylib /usr/lib/libSystem.B.dylib`. Diagnostic only (not in check.sh): with C04's libSystem built from `runtime/libsystem/src/libsystem.S`, it is `missing_dylib /usr/lib/libresolv.9.dylib` (F08-2); with an empty stand-in libresolv and dylib slides 0x200000000 / 0x210000000, it is `fail rebase_target_outside_image 0x1002bd4a8`, a rebase whose target is the end of `__DATA` (0x100280000 + 0x3d4a8). Before F08-1 the planner refused `malformed segment bounds` at the `__DWARF` command (offset 0x5f0), and `unsupported flat_namespace` without DWARF. |

No Go program ran on Tirol. The host oracle only fixes expected bytes. It is not Mac evidence.

## Negative controls (`tests/negatives.py`)

Each mutant must be rejected:

- two-level flag set (DRIFT + BAD_HASH)
- a renamed import (UNROUTED)
- a dropped route (UNROUTED)
- tlsinit scan bound patched 512→256 (TLS_EVIDENCE)
- a truncated image (reader refuses)
- the survey answer used in place of the subject's link answer (PLAN_)
- a changed exit or stderr in the oracle (ORACLE_)

`check.py` also requires
our bind reader and `llvm-objdump --bind` to agree on all 68 bind sites (READERS_DISAGREE).

## Proposed children

| ID | Need | Owner |
|---|---|---|
| F08-1 | accept and skip file-only segments (`vmsize 0`, prot `---`); plan flat binds as load-order lookups | done in A12 runtime/plan; C05 must skip `vmsize 0` |
| F08-2 | flat-namespace lookup at run time (planned by F08-1); tolerate a linked dylib with no binds | L02 runtime/dyld |
| F08-3 | TSD: `pthread_key_create`/`setspecific` over the TPIDRRO_EL0 word array; reconcile with C04's errno word | L06 runtime/libpthread + C04 contract (coordinator) |
| F08-4 | `TPIDRRO_EL0` set on the initial thread and every new thread; EL0 counter and DCZID access | B05/B07 (initial thread), K01 (new threads) |
| F08-5 | once C06 merges and F08-1/2 land, add gofmt as a guest launch case; expect `FAULT n <reason>` until R1–R10 exist | C06 integration/dynamic |

R1–R10 in `go/routes.json` go to existing tickets (L06/K01/F03, K03/F06, F02/K02, F01/K05, F07,
K10, K11, L14/L11).

## Unsupported surfaces (exact)

Everything in R1–R10, F08-2, F08-3 and F08-4. Which of these gofmt reaches at run time is
unknown: the report's `import_users` list is static, and a Mac trace would be needed. DIT
(`msr DIT`) is used only by `crypto/subtle` paths, which gofmt does not call; this has not been
verified at run time.
