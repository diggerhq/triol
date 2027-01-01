# C01 native C probe

A tiny original C command-line tool (`src/probe.c`), built on a reference Mac with a normal
`cc` link (default dyld startup through `LC_MAIN`, libSystem, no custom entry), then frozen: its
SHA-256, build command, derived layout facts and native outcomes for 20 cases are committed. The
binary is not; it is on a private Modal Volume (below).

**Status: native capture done.** On a Limrun macOS VM, the A09 harness reports `native_status: native`.
The VM is a reference host, not bare metal.

| | |
|---|---|
| Probe sha256 | `ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b` (34632 bytes; a second build gave the same bytes) |
| Source sha256 | `cbbb0af028091dd9017c358de6304e96eaa267a74f5b687cdd99cfd3440a75f7` |
| Build | `cd fixtures/native && cc -std=c11 -D_POSIX_C_SOURCE=200809L -O1 -Wall -Wextra -Werror -o probe src/probe.c` |
| Host | macOS 27.2.1 (26B131), Darwin 27.2.0 `RELEASE_ARM64_VMAPPLE`, VirtualMac2,1, Apple M4 (Virtual), `hw.optional.arm64` 1, `sysctl.proc_translated` 0, 16 KiB pages |
| Tools | Apple clang 21.0.0 (clang-2100.4.1.1), ld-27106.1, Xcode 27.2 (27B52), SDK 27.2 (26B118), CLT 27.3.0 |
| Layout | thin `ARM64` / `ALL` (not arm64e), `MH_EXECUTE` PIE, `__PAGEZERO`, `__TEXT`, `__DATA_CONST`, `__LINKEDIT` at 16 KiB, `LC_MAIN` entryoff 1200, chained fixups, ad-hoc linker signature, `LC_BUILD_VERSION` macOS minos 27.2 |
| Stored | Modal Volume `tirol-reference` (private): `c01/ee6089470ea3…` (binary), `.build.log`, `.capture.tgz` |
| Dependencies | `/usr/lib/libSystem.B.dylib` only; 24 imports including compiler runtime `___udivti3` and `___chkstk_darwin`, both bound to libSystem (`clang_rt.osx.a` is on the link line but contributes no local code) |

## Cases (`cases.json`, A09 v0 format)

Empty (no args, empty argument, unread stdin), normal (echo, fixture read with checksum, 128-bit
divide), long (100000 bytes through stdio, one 4096-byte argument), Unicode (UTF-8 echo,
per-argument byte and code-point counts) and failure (interleaved stdout/stderr exit 3, exits
9/255/65/64/66, ENOENT, EISDIR on `read(".")`, EBADF, SIGABRT). Each ran 3 times in each of
2 sessions; all 6 runs were identical per case. Records are in `expected/`.

## Commands

```sh
fixtures/native/check.sh                      # Linux: verify committed evidence + 33 tests (no Mac)
python3 fixtures/native/native.py verify      # source, cases, records, summaries, manifest and facts.json agree
python3 fixtures/native/native.py compare fixtures/native/expected OBSERVED/records
```

On the reference Mac (from a copy of `qa/` and `fixtures/native/`): `sh fixtures/native/mac-capture.sh`
writes `out/` (build, raw inspection, two capture sessions, rebuild, `facts.json`).
A guest comparison must run the exact binary with the sha256 above; `compare` rejects a rebuilt substitute.

## Files

| Path | What |
|---|---|
| `src/probe.c` | The probe. Modes are listed in its header comment. |
| `native.py` | `host`, `build`, `inspect`, `capture`, `compare`, `verify`, `facts`. Reuses `qa/reference/harness.py` unchanged; only the artifact block names this probe. |
| `manifest.json` | Frozen artifact: sha256, size, build command, volume paths; reference host; sha256s of the summaries and `facts.json`; layout facts. |
| `expected/` | 20 native records (A09 record v0). |
| `evidence/` | `facts.json` (OS and toolchain versions, link-plan facts, layout, binds, signature flags, all derived from the raw listings), the A09 host description and both session summaries. |
| `test_native.py` | Consistency tests and negative controls: an edited expected record (exit or stdout) not matching the session summaries, summaries rewritten to match (caught by their manifest sha256), sessions disagreeing, flipped byte, changed exit, signal as exit, strerror text, substitute binary, native claim on Linux or translated host, missing/extra records, source drift, edited `facts.json`, arm64e, custom entry or extra lib in the link plan, bind from another library, translated host, facts for another binary, fat file, LC_UNIXTHREAD, extra dylib, 4 KiB segment, wrong platform. |

Per the A11 decision (`docs/decisions.md`, 2027-01-01), the raw Apple tool listings (otool, nm,
dyld_info, codesign) and the `cc -###` plan are not in Git. They, the binary and the exact build
log are on the private Modal Volume `tirol-reference`:

| Volume path | sha256 |
|---|---|
| `c01/ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b` | `ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b` |
| `c01/ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b.build.log` | `98993638bcf91435df4eb574eb16ced45d38497ecbd25130d568682f074b76aa` |
| `c01/ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b.capture.tgz` | `f4db923caa1348dd262b6a6ac7209c8364c3318ee62717add526a69ca68128b7` |
