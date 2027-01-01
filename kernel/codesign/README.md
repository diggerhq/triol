# tirol-codesign (K08)

Code signatures for Tirol: parse the `LC_CODE_SIGNATURE` superblob, verify code-page hashes when pages are mapped, keep per-process `csflags`, and answer `csops` / `csops_audittoken`. Policy modes record, warn and enforce; ad-hoc signatures are accepted in every mode. No Apple trust chain, no notarization, no CMS verification. `no_std`, `forbid(unsafe_code)`, no allocation, no external crates.

```sh
kernel/codesign/check.sh            # fmt, clippy -D warnings, host tests, independently signed binaries, aarch64-unknown-none-softfloat build
MUTATE=1 kernel/codesign/check.sh   # also the mutation sweep (23 planted bugs, each must fail a test)
```

`check.sh` also builds `guest/` (bare-metal aarch64, same crate) with the signed binaries embedded and runs it under `qemu-system-aarch64 -M virt`: each binary is parsed, every page verified in enforce mode, STATUS and CDHASH read back through `csops`, and the flipped-byte copy must be killed. Guest cdhashes must equal `tools/independent.py`'s. Harness negative control: a pre-tampered binary must make the guest fail.

`check.sh` signs `fixtures/exit0.s` with every independent signer on PATH: `ld64.lld -adhoc_codesign` (CI has it), `rcodesign` (entitlements + hardened runtime; SHA-1 + SHA-256), `ldid -S`. Missing signers print `NOT RUN`. `tools/independent.py` (stdlib Python, shares no code with the crate) reads each file a second time; the Rust cdhash, hash type, slot count and page check must agree with it.

## API

- `find_signature(macho)` → `SignatureRange`; `Signature::parse(macho, range)`: superblob, every CodeDirectory (slot 0 and alternates 0x1000–0x1004, versions 0x20001–0x206xx, SHA-1 / SHA-256 / SHA-256-truncated / SHA-384, page sizes 4–64 KiB or one page), requirements, XML (slot 5) and DER (slot 7) entitlements, CMS wrapper. Special-slot hashes are checked for every CodeDirectory; the strongest hash is used. `verify_all_pages`, `CodeDirectory::cdhash`, `page_matches`.
- `CsProcess::exec(pid, pidversion, macho, mode)`: exec-time flags `CS_VALID | CS_SIGNED | (CD flags & CS_ALLOWED_MACHO)`, plus `CS_ADHOC` when there is no CMS content (ldid omits the CD flag) and `CS_GET_TASK_ALLOW` when the entitlement is `true` (DER preferred). Enforce refuses unsigned or malformed files (`ExecDenied`); record and warn run them with flags 0.
- `CsProcess::on_map(file_offset, bytes, executable)` → `Valid | Tolerated | Kill(reason)`: hashes every signature page in the mapped range. A mismatch, a short or misaligned page, or an executable page past the code limit is invalid: record logs it; warn logs it and clears `CS_VALID`; enforce sets `CS_KILLED`, clears `CS_VALID` and returns `KILL_INVALID_PAGE` (SIGKILL, CODESIGNING, code 2, "Invalid Page"); later faults stay refused.
- `csops(procs, caller, pid, op, buf)` / `csops_audittoken(…, token)`: STATUS, CDHASH, ENTITLEMENTS_BLOB, DER_ENTITLEMENTS_BLOB, BLOB, IDENTITY, TEAMID read any process (blob ops need `CS_VALID` or `CS_DEBUGGED`; short buffers get an 8-byte header with the real length and `ERANGE`). MARKINVALID (kills when `CS_KILL`), MARKHARD, MARKKILL, MARKRESTRICT, SET_STATUS (only `CS_SET_STATUS_ALLOWED`), CLEAR_LV act on the caller only (`EPERM` otherwise). The audit token must match pid (word 5) and pid version (word 7), else `ESRCH`. PIDPATH, PIDOFFSET, CLEARINSTALLER, CLEARPLATFORM, VALIDATION_CATEGORY return `Unsupported(op)` for the syscall layer to report as T0 UNSUPPORTED; unknown ops `EINVAL`.

## Evidence

- `tests/real.rs`: four binaries from three independent signers (lld linker-signed, rcodesign ad-hoc with XML+DER entitlements and runtime, rcodesign SHA-1+SHA-256, ldid SHA-1+SHA-256 without the ad-hoc flag) load in enforce mode, every 16 KiB page verifies, cdhash matches the Python reading; one flipped code byte kills each with the invalid-page reason. Log: `evidence/check.log`.
- QEMU guest (aarch64, `qemu-system-aarch64` 11.1.2 here, CI's Debian QEMU in CI): the same four binaries pass and the flipped copies are killed; cdhashes equal the Python reading; the tampered-binary control fails the run as it must.
- `tests/parse.rs`: all CodeDirectory versions × hash types × page sizes; 23 hostile signatures, each refused with the named error; covered slot without its blob; ld64-style short last page; code limit reaching into the signature.
- `tests/pages.rs`: the negative control at seven offsets (header page, every signature page of two VM pages); warn and record behaviour; executable past the code limit; short and misaligned maps; unsigned and malformed files per mode; exec flags.
- `tests/csops.rs`, `tests/entitlements.rs`, `tests/sha.rs` (FIPS 180-4 vectors plus 300 lengths against Python hashlib).
- `vectors/v0.json`: five deterministic fixtures with cdhash, exec flags and flipped-byte verdict per mode (rewrite with `TIROL_WRITE_VECTOR=1`).
- `mutants.py`: 23 planted bugs, all caught.

## Pending a Mac capture (hypotheses until then)

`probe/run-mac.sh` builds `probe/csprobe.c` on a Mac, signs it four ways (linker, `codesign -s -`, with entitlements, with runtime; a Developer-ID binary via `DEVID=path`), prints each one's csops answers and the flipped-byte exit status and crash-report termination fields. Not yet run. Until it is, these are unverified:

- exec `csflags` on macOS (whether the kernel adds `CS_KILL`/`CS_HARD`/`CS_ENFORCEMENT`, platform or `CS_DEV_CODE` bits for ad-hoc and Developer-ID binaries);
- the kill reason's namespace/code (`CODESIGNING` / 2 "Invalid Page" is the commonly reported form) and `KILL_MARKED_INVALID`'s code;
- the errno for short STATUS/CDHASH buffers, TEAMID without a team (`ENOENT` here), and empty-entitlement answers.

The Developer-ID positive case needs that capture: this crate parses a CMS-wrapped, team-id signature (tests use a synthetic one) but no real Developer-ID binary is in Git or has been run.

## Stubs

- Guest load of Mac binaries: C05 (`runtime/start`) is now on main, but the hook-up lives outside `kernel/codesign`. `CsProcess::exec` at exec, `on_map` in the pager's file-fault path (B01/B05 task memory) and `csops`/`csops_audittoken` in the BSD syscall table (169/170) are not wired; the QEMU guest drives the same entry points directly.
- Developer-ID positive case: no real Developer-ID binary has been loaded. Source to be an open-source signed release whose licence allows it, or the Modal Volume `tirol-reference` at `K08/<sha256>`; never Git.
- Mac-observed facts: flags, errno values and kill reason below are hypotheses until one macOS VM capture with `probe/run-mac.sh`.

## Limits

- Main executable only; dylibs, library validation, launch constraints and `CS_REQUIRE_LV` semantics are not implemented (the flag is only carried).
- Requirement blobs are bounds- and hash-checked, never evaluated. CMS content is not verified.
- Thin arm64 Mach-O only; fat files must be sliced first. Scatter vectors are refused.
- The event log keeps the first 8 events (`event_count` has the total).

## Sources

Blob magics, slot numbers, CodeDirectory field layout, flag bits and csops operation numbers are public interface facts: the on-disk format as written by the open signers used here (LLVM lld, rcodesign, ldid) and read back by this crate, and the constants' documented names. No Apple source, SDK header or Apple binary was opened or copied in this thread; `probe/csprobe.c` declares `csops` from its public prototype. SHA-1/SHA-256/SHA-384 follow FIPS 180-4.
