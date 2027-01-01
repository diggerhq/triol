# spec/arm64: ARM64 Darwin ABI facts (ticket A02)

A versioned (`v=0`) fact sheet for the raw kernel boundary a thin, non-arm64e
macOS arm64 binary crosses, with test vectors, original call sites and a
stdlib-only checker. It covers the three v0 calls (exit, write, getpid), user
entry, stack, the error flag, errno and unsupported calls, split into raw BSD,
Mach traps, Mach messages, machdep and library layers.

| File | What |
|---|---|
| `facts.json` | 62 facts: id, per-fact `rev`, layer, key, value, basis, source (doc, revision, licence, anchor), confidence, status, open question |
| `sources.json` | Pinned sources: XNU `xnu-12377.121.6` (commit `9b6e759…`) with a SHA-256 per file, Apple's arm64 doc, Go 1.12 notes |
| `PROVENANCE.json` | A11 sidecar: this directory as original model-generated support work; XNU, Go notes and LLVM as external records (XNU reading approved, A11 decision 2) |
| `vectors.json` | 4 success + 6 error register vectors, each with a `macos` and a `tirol-v0` expectation |
| `callsite.json` | 3 original call sites (hex words + source) with expected decoding and ABI reading |
| `decode.py` | Minimal A64 decoder (MOVZ/MOVN, SVC, B.cond, BL, RET) written from the Arm ARM field layouts |
| `check.py` | Validator, reference model and call-site reader |
| `test_check.py` | 3 positive tests and 19 negative controls |
| `evidence/` | Logs of the runs reported in the PR |

## Commands

```sh
python3 spec/arm64/check.py                 # offline: schema, conflicts, vectors, call sites, contract anchors
python3 spec/arm64/check.py --llvm          # + llvm-mc/llvm-objdump cross-check (LLVM on PATH)
python3 spec/arm64/check.py --online        # + fetch pinned sources, verify SHA-256 and every anchor
python3 -m unittest -v spec/arm64/test_check.py
```

## Kinds of evidence, kept apart

- `published_source`: XNU at the pinned tag. Each fact quotes an anchor that
  `--online` finds in the file, whose hash must match. Facts only: no code is copied.
- `published_doc`: Apple's arm64 doc and the Go 1.12 notes. These pages move, so
  their anchors decide the check and a changed hash is reported.
- `synthetic_convention`: Tirol v0 choices from `docs/contracts.md`, each
  quoting the contract. A synthetic value that differs from a published one must
  name it in `diverges_from`.
- `macos_observation`: none yet. There is no authorized Mac, so
  `target.reference_os` is null and `image.static_runs` is `blocked`.

"macOS" expectations in `vectors.json` are therefore derived from source, not observed.

## What v0 consumers should know

- The v0 numbers (svc #0x80, x16, exit 1, write 4, getpid 20, carry + positive
  errno in x0) match XNU at the pinned tag. The kernel clears C before each
  BSD call and zeroes x1 on error. ENOSYS is 78, not Linux's 38.
- XNU never reads the SVC immediate, and it truncates a BSD number to 16 bits.
- An unknown BSD number on macOS posts SIGSYS, which kills the process by
  default. An invalid Mach trap raises EXC_SYSCALL. Neither returns ENOSYS to
  an unhandled caller.
- A real macOS exec puts argc/argv/envp/apple at SP (plus the mach_header only
  when dyld is used). The v0 x0/x1 challenge entry is synthetic only.
- A 64-bit arm64 image needs a hard page zero over the low 4 GiB for XNU to load it.

## Unsettled (status != settled)

`bsd.entry.imm_ignored`, `bsd.unsup.sys_invalid`, `errno.write_efault`,
`msg.nr.mach_msg2`, `msg.header`, `syn.unknown_call`, `syn.nr_width`
(unsettled), and `image.static_runs` (blocked on a Mac). Each carries its
question in `facts.json`.

## Provenance

All files here were written for A02 by an AI agent (Claude, OpenComputer
thread), working from the public sources listed in `sources.json`. The XNU
files are APSL-2.0 and were only read for interface facts; Mohamed Habib approved that direct reading (A11 decision 2). No Apple SDK,
binary, or shared-cache content was used. The call sites are original.
This is not a legal review (that is A11).
