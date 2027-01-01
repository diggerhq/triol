# A03 — real binary target and sealed holdout

Owner path: `research/targets/`. No third-party binary is committed: only metadata,
an acquisition recipe and checks. Everything here is observed from the vendor
file without executing it.

## Primary target: jq 1.8.2 `jq-macos-arm64`

| Field | Value |
|---|---|
| Release | https://github.com/jqlang/jq/releases/tag/jq-1.8.2 (tag commit `34f7186b`) |
| SHA-256 | `2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e` (GitHub asset digest and vendor `sha256sum.txt` agree) |
| Image | thin Mach-O 64, arm64 `CPU_SUBTYPE_ARM64_ALL` (not arm64e), MH_EXECUTE, PIE, LC_MAIN via `/usr/lib/dyld` |
| Min OS / SDK | macOS 14.0 / 14.5 |
| Dependencies | `/usr/lib/libSystem.B.dylib` 1345.120.2 only; no rpaths, no weak imports |
| Fixups | chained (`DYLD_CHAINED_PTR_64_OFFSET`, 16 KiB pages), 135 binds, 1232 rebases, all bound at load |
| Initializers | none in the image; TLS present (`__thread_vars`, `__thread_bss`, `_tlv_bootstrap`) |
| Signature | ad-hoc, linker-signed, no CMS or team id |
| License evidence | `COPYING` (MIT, plus decNumber ICU and Lucent notices) and `vendor/oniguruma/COPYING` from the release tarball, hashes in the manifest. Evidence only, no clearance claimed (A11). |

Dependencies do not dominate (one dylib), so jq stays the primary target. Import
families (`inventory/*.families.json`): libm 46, stdio 24, memory 12, string 12,
process/env 11, time 8, filesystem 7, pthread 6, hardening 5, ctype/locale 3, TLV 1.

Cases (`manifests/jq-1.8.2-macos-arm64.json`): `normal-add` (`jq -M -c '.a | add'`
on `{"a":[1,2,3]}`) and `fail-truncated-json` (same filter on `{"a":`). Expected
bytes are **blocked** pending a native macOS arm64 capture (A09); nothing is
inferred from a Linux or rebuilt substitute.

## Holdout

`holdout/sealed.json` holds only a commitment to a second public thin arm64 macOS
CLI. The opening (identity, hashes, nonce) goes privately to the G evaluator;
`tools/holdout.py verify OPENING` proves it later.

## Files

- `tools/machoprobe.py` original stdlib reader: header, load commands, chained fixups and classic dyld-info opcode streams, TLS/initializer sections, code signature
- `tools/inventory.py` runs probe, `llvm-objdump` (LLVM 19.1.7) and `rabin2` (radare2 6.2.6); fails on any disagreement
- `tools/families.py` import grouping for C02 planning
- `acquire.sh ID DIR` lawful fetch plus digest check, refuses to write inside this tree
- `check.sh` the test command

## Test

```
./check.sh            # fetch + digest + three-reader reproduction + unit tests
./check.sh --offline  # unit tests and metadata checks only
```

Needs `python3`, `curl`, `llvm-objdump`, `rabin2`.
