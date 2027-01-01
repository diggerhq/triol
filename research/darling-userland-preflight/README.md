# I02-2 · local preflight

[Assignment](../../first-wave/next/I02-2.md) claimed on `worker/I02-2`.
This is a diagnostic on the pins in `preflight.sh`. It changes no I02 verdict,
reference, guest artifact or shared manifest.

## Replay

On Linux with Docker, Git, curl, Python 3.11+, a C linker, Cargo/Rust ≥1.85,
LLVM 19 (clang, lld, llvm) and qemu-system-arm, from the repository root:

```sh
d=research/darling-userland-preflight
# For a shallow clone, fetch the base and the parent histories of the six pins.
git fetch origin main refs/pull/{364,371,367,369,337,340}/head
"$d/preflight.sh" /tmp/i02-fresh
```

Use a fresh path outside the checkout. By default the script downloads and
digest-checks A03 jq and runs the pinned I02 Debian build. For a local rebuild
already on disk set `BUILD=/path/to/out/build`. Set `JQ_DIR` to reuse an existing
jq-macos-arm64 (still digest-checked). With `COMPOSE_ONLY=1`, run the resulting
scratch copy of `run.sh /path/to/out/build` inside the toolchain container.
The two child snapshots include their respective parents. Each negative
uses the whole corresponding pre-stack main subtree, retaining the other
two owners' fixes. No upstream files are patched.

## Interpretation

* The unchanged eval probe links only L04. A successful plan is booted with
  C05's harness under local QEMU TCG. The harness records its own serial
  protocol, distinct from a T0/G3 result.
* Use the first D01 argv with the same ordered store as #340 (jq, interpreter,
  L04, final libSystem and 35 other final images). Check each Mach-O against
  the I02 table before staging. The separate zero-length capacity probe and
  15 isolated argv runs only test admission and dependency lookup.
* Sample the first 20 distinct non-kernel re-exports in that order. Relink
  the empty main once per row with that row as its sole required library.
  Keep the same 39 store slots. This exercises the selected row even when
  libSystem would otherwise stop traversal. A dependency can stop the plan
  before any selected image is mapped. No row is graded by these probes.
* Raw logs, launch data and binaries stay in scratch. The offline check
  validates the recorded observations and sample identities only.

## Separate planner boundary

`boundary.py` uses the probe object to make 32 independent empty dylibs
with unique install names and slides. With dyld separately staged, tstart
accepts main + 31 dylibs and refuses main + 32 at `boundary32.dylib`
(`PlanError::TooManyImages`). This isolates
[A12 MAX_IMAGES](https://github.com/diggerhq/triol/blob/dc336a851f/runtime/plan/src/plan.rs#L11)
from the C05 store. A closure of main + libSystem + 36 re-exports already
needs 38 planned images if traversed in full. This test stops at host
preparation and says nothing about executing those synthetic images.

## Worker return · blocked before the full rerun

Base `0e16b9dbab7f3cda154d8026b98f86ae644a13a7`, branch `worker/I02-2`.
[PR #401](https://github.com/diggerhq/triol/pull/401) records the result
commit. Only `research/darling-userland-preflight/` changed.

| Case | First stop | Owner |
|---|---|---|
| Empty + L04 | Both LC_CODE_SIGNATURE and LC_DYSYMTAB present. C05 K ENTER pages=41 fp=on, EXIT status=0 via=other pc=0x30000022c el0_traps=1 el1_traps=0 done | C05 harness, normal raw exit |
| jq normal-add | All 39 entries admitted. A12 reports malformed, “too many dependencies” in /usr/lib/libSystem.B.dylib at 3584 (0xe00). LC_REEXPORT_DYLIB 33 of 36 names /usr/lib/system/libunwind.dylib. | A12, new I02-2-1 |
| [20 probes](results.tsv) | 16 encryption_info with cryptid 0. Four weak_definition_coalescing on libsystem_c, libsystem_m, libdispatch and libdyld. All stopped on the requested image before boot. | A12, new I02-2-2 and I02-2-3 |
| Without C03-3 family | unsupported_command, cmd 29 in /usr/lib/system/libsystem_kernel.dylib | C03-3 |
| Without C05-2 family | store, “too many entries” at slot 33 /usr/lib/system/libcommonCrypto.dylib with both real and empty payloads | C05-2 |

All 15 isolated jq argv now stop on missing libSystem. The earlier TLS
refusal is gone. A12-1-1 mapping/binds, A12-1-2 registration and L01 TLS
remain untested. The probe does not verify signatures cryptographically.

### Proposed children

* **I02-2-1** (runtime/plan) cover 36 direct dependencies and at least
  38 planned images with checked limits. Test both boundaries, including
  the synthetic graph above. MAX_DEPS and MAX_IMAGES are independently 32.
* **I02-2-2** (runtime/plan) validate LC_ENCRYPTION_INFO_64 ranges and
  accept well-formed inactive metadata only. Keep nonzero cryptid unsupported.
* **I02-2-3** (runtime/plan) implement weak definition coalescing for the
  four MH_BINDS_TO_WEAK inputs. Check provider choice and missing weak binds.
* **I02-2-4** (runtime/plan, after I02-2-1/2) test and resolve re-export
  ordinals and cycles. The pinned parser explicitly marks LC_REEXPORT_DYLIB
  unsupported. This is a predicted follow-on, separate from measured stops.

### Local evidence

Debian trixie x86_64, LLVM 19.1.7, QEMU 10.0.13 TCG, Cargo/Rust 1.85.1.
C05 passed 28 steps and L04 23. L04 skipped its clang 21 byte comparison.
Darling 2e20fd3, 190 top-level pins verified. Stopped Ninja after the required
closure linked (libSystem action 2752, interrupted at 2862/17952). No full
inventory or G3 replay. [Input hashes](images.sha256) cover the 36 Darling
files used. [SHA256SUMS](SHA256SUMS) identifies the scratch logs, other inputs,
tools and results. Debug binary hashes can vary by build path.

Commands from the repo root with the scratch tree mounted at /w in the
test container and I02's build output at /out in the builder:

```sh
d=research/darling-userland-preflight
research/targets/acquire.sh jq-1.8.2-macos-arm64 /tmp/i02
# In the builder with research/darling-userland mounted read-only at /i02
OUT=/out JOBS=14 DARLING_APT=1 sh /i02/build.sh
# On the host
COMPOSE_ONLY=1 JQ_DIR=/tmp/i02 "$d/preflight.sh" /tmp/i02/final
docker exec -w /w/final i02test bash -ec 'export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang-19; ./run.sh /w/out/build'
"$d/check.sh"
python3 policy/provenance/check.py --repo
```

Original Apache-2.0 support code and measured metadata. No external source
or binaries included. Independent rerun, review and merge remain with the coordinator.
