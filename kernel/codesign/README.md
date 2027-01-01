# K08 signing preflight

Run `kernel/codesign/check.sh` from the repository root. Use Rust 1.90.0
with rustfmt, clippy and aarch64-unknown-none-softfloat, llvm-mc, llvm-objcopy and ld64.lld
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
The original preflight log covers EL1 only. See evidence/k08-2.log for EL0.

The [single Mac capture](https://github.com/diggerhq/triol/blob/49a6036bf38cb617cd753d7ba3ebcb1deced2ed5/kernel/codesign/README.md)
supports linker STATUS 0x22020201 and the invalid-page reason. Developer ID
STATUS and entitled results are local expectations. The Mac killed an
ad-hoc entitlement sample at launch for an undetermined reason. This
profile permits structurally valid, hash-covered entitlements.

## K08-2 isolated EL0 checks

Use `CsProcess::load_verified` to require eager integrity verification
before selecting record, warn or enforce for subsequent pager events.
This does not authenticate CMS, grant entitlements or replace linker policy.

The single-CPU harness maps one verified 16 KiB RX page, an unmapped
guard and a private RW/NX stack. The main slides match C06 A and B.
A07 traps return to the harness after each SVC. The signed test Mach-O
uses LC_MAIN and the original payload in fixtures/query.s. It queries
STATUS, XML and DER through 169 and 170 and exits zero. The harness
checks all six stack results. A separate negative program requests
validation category and must produce T0 UNSUPPORTED. These are diagnostic
records in a component test, not a gate transcript.

For the pinned GitHub CLI release the harness verifies the whole image
and rechecks the staged entry page. It executes only the unconditional
branch at LC_MAIN. The deliberately unmapped target must raise an
instruction translation fault at the decoded address. The release's
csops checks run at EL1. No dynamic initialization or CLI execution
beyond that branch is claimed.

The host grades linker STATUS and invalid-page termination against
integration/signatures/reference.json. No matching Developer ID or
present-entitlement capture was found. Reproduce the shared launcher
boundary with `sh integration/signatures/guest.sh` from the root. Its
XML and DER queues require refusal before publication. At 138c158b
runtime/linker/src/enforce.rs also excludes nonempty CMS and requires
maxprot RX, whereas this release has maximum RWX and initial RX.
