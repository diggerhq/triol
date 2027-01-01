# K08 signing preflight

Run `kernel/codesign/check.sh` from the repository root. Use Rust 1.90.0
with rustfmt, clippy and aarch64-unknown-none-softfloat, llvm-mc and ld64.lld
(21.1.8 here), Python 3, curl, sha256sum, timeout and qemu-system-aarch64
(11.1.2 here). Supply K08_DEVID as an absolute path to the pinned macOS
arm64 gh executable for offline testing. Otherwise the script fetches the
release in PROVENANCE.json. A missing input fails the check. Cargo tests
alone omit the full input and guest checks.

`CsProcess::load_enforced` prepares per-process state for a thin arm64
main image and verifies every code slot up to LC_CODE_SIGNATURE. The
strongest supported CodeDirectory controls page verification. All directories
must bind any embedded requirements and XML/DER blobs. Retrieve the raw
blobs through csops operations 7 and 16. DER takes precedence for
get-task-allow. Requirements and CMS remain opaque. Neither signer identity
nor entitlements establish trust. No Apple trust chain or notarization.

For demand paging use `CsProcess::exec` and call `on_map` before publishing
each frame. Record logs a mismatch, warn also clears validity, enforce
returns a kill decision. The caller owns frame isolation, termination and
reporting unsupported csops through T0.

## Evidence and boundary

The QEMU EL1 harness uses a 16 KiB granule. It processes lld's ad-hoc
executable, the unmodified Developer ID release, and three generated
fixtures with XML, DER and both. It checks STATUS, CDHASH and both blob
queries, then changes one byte in a copied frame. See evidence/guest.log.
Python independently checks code slots and CDHashes. tests/load.rs also
changes each entitlement blob without updating its covered hash.
The release is input data only. No payload executes.

The [single Mac capture](https://github.com/diggerhq/triol/blob/49a6036bf38cb617cd753d7ba3ebcb1deced2ed5/kernel/codesign/README.md)
supports linker STATUS 0x22020201 and the invalid-page reason. Developer ID
STATUS and entitled results are local expectations. The Mac killed an
ad-hoc entitlement sample at launch for an undetermined reason. This
profile permits structurally valid, hash-covered entitlements.

Full EL0 loading remains blocked outside K08. Reproduce on c1442a55 with
`cargo test --locked --manifest-path runtime/linker/Cargo.toml --test load unmeasured_command_fails_explicitly -- --exact`.
One LC_CODE_SIGNATURE command yields UnsupportedCommand 0x1d before
any mapping. The runtime/linker owner must add a verified signed path.
