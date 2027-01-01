# D02: the same workloads on alternatives

D02 runs the D01 frozen corpus (jq 1.8.2, 15 cases: 7 valid, 8 invalid) on every
runtime we could reach. It uses the same binary hash, the same case file and the
same A09 comparison everywhere, and it records results, failures, setup, boot,
memory and per-job wall time. Architectures and accelerators are kept apart:
each row names its host ISA, the guest ISA and how the guest code executes.

- Corpus: `qa/external/cases/jq-1.8.2-macos-arm64.json`, sha256 `5ef8dc5e70c4d5fd621a11dd50421c4622ff38f6c5905d86e3ebf537b43dc584`
  (D01, PR #22, `worker/D01` @ `069ca436ed2cb154f534e7f2041b9b4bece2d4e5`)
- Pinned artifact: jq 1.8.2 `jq-macos-arm64`, sha256 `2d75340ba57a4b4b4c8708a21c2dc8e958a48aaa8bba13b27f77f6e4c0eca07e`
- Expected records: D01's native Mac records in `qa/external/expected/jq-1.8.2-macos-arm64/`
- Comparison: `qa/reference/harness.py` (A09) `execute` + D01's `make_record` and `compare`, byte-exact
  on stdout, stderr, exit, signal, timeout and file effects. Nothing is normalized or allowed to differ.

## Results

Rows with "pinned" ran the exact D01 artifact. "control" rows ran a different
jq 1.8.2 build and are comparable only on behaviour (the artifact-sha field is the
only divergence they are allowed). Each case ran 6 times (`--repeat 6`).

| System | Host ISA | Guest ISA / execution | Artifact | Pass / fail / flaky | First exec | Cold median | Warm median | Peak RSS median |
|---|---|---|---|---|---|---|---|---|
| macOS 27.2.1 (26B131), Limrun VM, Apple M4 (Virtual) | arm64 | arm64, native (VM, HVF) | pinned `2d75340b` | **15 / 0 / 0** | 100.7 ms | 2.5 ms | 2.5 ms | 2.8 MiB |
| Scion 0.6.3, Modal gVisor, run 2 | x86_64 | arm64 Mach-O, dynarmic JIT | pinned `2d75340b` | **15 / 0 / 0** | 119.5 ms | 107.4 ms | 108.2 ms | 53.8 MiB |
| Scion 0.6.3, Modal gVisor, run 3 | x86_64 | arm64 Mach-O, dynarmic JIT | pinned `2d75340b` | **15 / 0 / 0** | 65.7 ms | 60.5 ms | 61.2 ms | 53.8 MiB |
| Scion 0.6.3, run 2 / run 3 | x86_64 | x86_64 Mach-O, native | control `e94b266e` (jq-macos-amd64) | 15 / 0 / 0 ×2 | 23.4 / 18.8 ms | 23.4 / 19.3 ms | 23.7 / 19.1 ms | 36.1 MiB |
| Linux, Modal gVisor, run 2 / run 3 | x86_64 | x86_64 ELF, native | control `b1c22172` (jq-linux-amd64) | 15 / 0 / 0 ×2 | 7.5 / 4.5 ms | 6.1 / 4.1 ms | 6.1 / 4.1 ms | 29.4 MiB |
| qemu-user 8.2.2, run 2 / run 3 | x86_64 | arm64 ELF, TCG | control `8b85c817` (jq-linux-arm64) | 15 / 0 / 0 ×2 | 66.1 / 34.1 ms | 55.9 / 32.9 ms | 55.6 / 32.5 ms | 29.5 MiB |
| PureDarwin @d475298 (XNU 25.5.0 DEBUG), QEMU 10.2.4 virt TCG, this thread's host | x86_64 | arm64 XNU guest, TCG | pinned `2d75340b` (hash verified in guest) | **0 / 15 / 0**: dyld aborts, `_scalbln` missing from libSystem | n/a | n/a | n/a | host QEMU 5.0 GiB |
| Tirol (main) | x86_64 | arm64 kernel, QEMU virt TCG | — | **unsupported**: no user-mode loader yet | | | | |

Definitions (also written into every `summary.json`):

- **wall**: fork to `wait4` of the runtime process, measured inside a small wrapper
  (`tools/altrun.py`). The wrapper's own overhead is ~1 ms (`measure-self`).
- **first exec**: run 0 of the first case in a fresh process tree after the runtime was installed.
  That is the nearest thing to a cold page cache we could get without rebooting the host.
- **cold**: run 0 of each case in this process. **warm**: runs 1–5 of the same case.
- **peak RSS**: `ru_maxrss` of the runtime process (Darwin's value in bytes is converted to KiB).
- Runs 2 and 3 used the same Modal shape (16 CPU, 32 GiB, gVisor 4.19) 35 s apart. They still
  differ by up to 2× on time, so Modal timings are noisy and only the ordering is meaningful.
  RSS is stable.

Reading the table:

- **Scion reproduces the D01 corpus byte for byte** on the pinned arm64 artifact: 30/30 case runs
  across two sandboxes, with no flakes. The arm64 path costs ~3× the x86_64 Mach-O path and
  ~15× native Linux on the same host. That gap is the dynarmic JIT, not the Mach-O loader.
- The macOS VM gives the reference: 2.5 ms/job warm, with a 100 ms first exec (dyld and
  signature checks after the copy).
- Cross-host timings (Apple M4 VM vs Modal x86_64) are **not** equal-compute. See Cost.

## Setup

| System | Setup | Wall |
|---|---|---|
| Scion 0.6.3 @`21f78c4d` | apt, rustup, clone, fetch-deps, dynarmic (win + linux), rust targets, build-core | 3 min 14 s total (build-core 85 s) |
| Tirol kernel (main) | apt qemu, rust 1.90.0, `make`, 6 boots, panic negative | 26.4 s whole stage |
| PureDarwin @`d475298` | Nix + Hydra substituter via A10-R's `run_local.sh` (22 + 5 drvs built) | image 182 s + runner 152 s (local, 16 vCPU) |
| macOS VM | Limrun device, copy of the binary + repo subset, system python 3.9.6 | not timed |

Scion `bin/scion` sha256 `1a28bcacfbec9307e15f50267d03dcb215b75516e3ad528f839343bf00fd9ddb` matches A10 (`research/baselines/`).

## Boot

| System | Boot to | Wall | Peak RSS (host QEMU) | Samples |
|---|---|---|---|---|
| Tirol (main), QEMU 8.2.2 TCG, 512 MiB | `TIROL READY` | 0.10–0.12 s (median 0.11 s) | 79.2 MiB (81 032–81 208 KiB) | 6/6 ok + panic negative ok |
| PureDarwin @`d475298` (A10 attempt 2) | launchd + console banner | 45.5 s | — | 1 (A10) |
| PureDarwin @`d475298` (A10 attempt 2) | `#` prompt (unproven) | 164.8 s | — | 1 (A10) |

These numbers are not the same milestone. Tirol's `READY` is a kernel that has set up EL1,
RAM and the 16 KiB granule. It has no userland. PureDarwin's prompt is a full XNU boot to a shell.
The comparison only shows that Tirol's startup cost is small enough not to matter for per-job
wall time. It says nothing about a future Tirol userland.

## PureDarwin

**Result: fail, 15/15, at load time.** Evidence: `evidence/puredarwin/local-run1/` (SHA256SUMS inside).

- First divergence, identical in all 15 cases and in `jq --version`:
  `dyld[N]: Symbol not found: _scalbln / Referenced from: /private/tmp/d02/jq / Expected in: /usr/lib/libSystem.B.dylib`,
  then SIGABRT (`RC=134`, where macOS gives 0 or jq's own status). jq's `main` never runs.
  PureDarwin's `libSystem.B.dylib` is 137 KB and lacks this libm export. The gap is in the **userland**, not XNU:
  the kernel loaded and ran the Mach-O and dyld.
- The jq bytes inside the guest are the pin: the guest read them off a second read-only raw virtio disk
  (`/dev/rdisk0`, found by Mach-O magic), and its own `shasum -a 256` printed `2d75340b…eca07e`.
- Boot (cold, fresh AAVMF vars): `launchd[1]` at 43.1 s, `Darwin/arm64` banner at 53.0 s, shell **proven** at
  66.5–67.1 s. The first probe at 30.9 s got no answer, and the next was due 30 s later, so 67 s is an upper bound.
  A10-R (`research/baselines-rerun/`) observed the prompt at 50.8–56.4 s over 4 boots, and Modal attempt 2 saw it at 52.3 s.
- Build on this host (16 vCPU, no KVM) with A10-R's `run_local.sh`: image 182 s + runner 152 s. Image sha256
  `edc47e00…` differs from A10's and A10-R's: the image derivation is not bit-reproducible (A10-R).
- Host cost: QEMU peak RSS 5.0 GiB for a 4 GiB guest. Each shell command round-trip over serial is 0.6–7 s,
  so per-job wall time inside the guest is not comparable and is not reported.

How it ran: `local/pd_jq_local.sh OUT` builds via A10-R, pads jq onto a raw disk, generates the command script
(`tools/pd_cmds.py`: find the disk, copy exactly 841 504 bytes, hash, run each case with `env -i`, its argv,
stdin and fixtures, print RC and hex dumps), and drives the serial console with `tools/serialdrive.py`.

Earlier attempts (kept in `evidence/puredarwin/`): Modal attempt 1's boot step failed in 13 ms (`/usr/bin/time`
missing, with stderr hidden). Modal attempt 2 booted to the `#` prompt at 52.3 s, but the driver missed it
because zsh pads the prompt with NULs. The driver now accepts a shell only when it evaluates `$((6*7))`
(`tests/test_serialdrive.py`: the NUL-padded prompt passes, an echo-only console never does, and the old driver
times out on the first case).

## Falsifiable benefit of the new kernel

Claim: **Tirol runs the raw-syscall probe that Scion cannot.** Scion translates
libSystem calls in user space. A10's probe `research/baselines/inputs/a10raw_arm64.s`
issues `svc #0x80` directly (x16 selector, per `docs/contracts.md`) to write
`A10 RAW OK` and exit 37. On Scion it diverges at the first `svc` (rc 1, no output;
`research/baselines/results.json`). Tirol takes that trap in the kernel.

- It fails if, once B02/B05 land, the probe on Tirol does not print `A10 RAW OK` and exit 37,
  checked through the A09 harness.
- Today it is **untested**: Tirol on main has no user-mode loader. Proposed as a child job.

A second, weaker claim that can be checked now: Tirol's kernel start cost (0.11 s,
~79 MiB host RSS) is more than two orders of magnitude below PureDarwin's time to a shell (50.8–67 s) and host memory (5.0 GiB). It fails if a
Tirol build that runs the D01 corpus takes more than 10 s from QEMU start to the first jq record.

## Cost

**Pending.** No equal-compute comparison was possible. The Mac reference ran on a
virtual Apple M4 and every alternative ran on Modal x86_64 under gVisor without KVM.
The per-job numbers above are not a price-performance claim.

## Untried and unsupported

| Combination | State | Why |
|---|---|---|
| Tirol running jq | unsupported | no user-mode loader on main |
| Darling | unsupported | x86_64 Mach-O only. The pinned artifact is arm64 (A10) |
| Scion on an arm64 Linux host | untried | no arm64 host in budget (Modal is x86_64 only) |
| Any KVM / HVF accelerated alternative | untried | Modal has no `/dev/kvm`. The Mac VM allows one VM and no nesting |
| PureDarwin on arm64 host with KVM | untried | same |
| PureDarwin with a fuller libSystem (libm exports) | untried | outside D02. The image is pinned at `d475298` |
| Windows Scion path | untried | out of scope. Only the dynarmic-win dependency was built because `build-core` requires it |

## Reproduce

```sh
research/comparison/check.sh                      # unit tests: positive and negative controls
# one runtime, same corpus (needs qa/external from D01):
python3 -m research.comparison.tools.altrun run --system NAME \
  --cases qa/external/cases/jq-1.8.2-macos-arm64.json \
  --expected qa/external/expected/jq-1.8.2-macos-arm64 \
  --exe jq-macos-arm64 --prefix /path/to/scion --repeat 6 --out out/NAME
python3 -m research.comparison.tools.report out/*/summary.json
# Modal stages (credentials from env, never printed):
research/comparison/modal/bundle.sh /tmp/bundle.tar
python research/comparison/modal/run_stage.py research/comparison/modal/scion_jq.sh /tmp/bundle.tar LOG
research/comparison/modal/extract.sh LOG out.tgz
```

`--control` is required for any artifact other than the pinned hash. It refuses the
pinned hash, and only the artifact-sha field is exempt from comparison.

## Layout

- `tools/altrun.py`: runner, wrapper and per-sample stats. `tools/report.py`: table and `results.json`.
- `tools/serialdrive.py`, `tools/pd_cmds.py`: drive a PureDarwin serial console.
- `modal/`: Modal stage scripts and the sandbox launcher. `local/pd_jq_local.sh`: the PureDarwin run on a local host.
- No stubs: D01 (`qa/external/runner.py`) and A09 (`qa/reference/harness.py`) are imported directly from main.
  All recorded evidence used the real D01 module (`d01_record_source` in each summary).
- `evidence/`: raw samples (`summary.json` holds every sample) and stage logs with no credentials.
