# A10: competing baselines

Two comparators, pinned and run on disposable Modal sandboxes. **Neither is a macOS reference.** Each result records system, host ISA, target ISA and accelerator; `results.json` is the machine-readable summary, and `evidence/` holds the raw logs.

Host for every run: Modal sandbox, x86_64, gVisor kernel 4.19, no `/dev/kvm` (so no hardware acceleration).

## Results

| System | Target ISA | Engine | Input | Result |
|---|---|---|---|---|
| Scion 0.6.3 @21f78c4 | arm64 | dynarmic JIT | `inputs/a10probe.c` | pass, rc 37; cold 37–49 ms, warm median 28–36 ms |
| Scion | x86_64 | native | `inputs/a10probe.c` | pass, rc 37; cold 25–34 ms, warm median 24–33 ms |
| Scion | arm64 | dynarmic JIT | `inputs/a10raw_arm64.s` (raw `svc #0x80`) | divergence: rc 1, no output |
| Scion | arm64 | dynarmic JIT | jq-1.8.2 macOS arm64 binary | pass; `.a\|map(.*2)` gives `[2,4,6]`, cold 129–143 ms, median 70–85 ms |
| Scion | n/a | n/a | truncated / non-Mach-O / missing | pass: rc 70 with a specific message |
| PureDarwin @d475298 | arm64 | QEMU TCG (planned) | `image-arm64-virt-minimal` | **blocked** before boot (see below) |

Ranges are run 1 to run 2. Startup versus runtime: `scion --version` (host-only startup, no guest code) takes 25–35 ms, so the probe's guest cost is a few ms above that, and most of jq's cost is guest runtime. Build cost: the Scion stage takes 272–290 s wall on 16 vCPU (apt 57–65 s, core build 105–118 s). No compiler latency is separable from dynarmic's JIT at this granularity.

The raw-trap probe is expected to diverge on a runtime that implements only libSystem entry points. With no macOS run to compare against, this records an observed difference and does not claim a Scion bug.

## PureDarwin blocker

First divergence (attempt 1, `evidence/puredarwin/pd_attempt1.log`): `nix build .#image-arm64-virt-minimal` substitutes 213 paths from `hydra.lab004.dev`, then the nar for `xnu-loader-aarch64-unknown-linux-gnu-0.1` fails with curl `Stream error in the HTTP/2 framing layer` (other paths get HTTP 502/504). Nix stops with `try '--fallback'`. Wall 8 m 40 s, 0 derivations built, no boot.

Smallest repro: on an x86_64 Linux host with Nix 2.28.3,

```
git clone https://github.com/PureDarwin/PureDarwin && cd PureDarwin
git checkout d475298d49e98a2bcded2588d2fbe5bfbfacdb0a && git submodule update --init
nix build -L .#image-arm64-virt-minimal \
  --option extra-substituters https://hydra.lab004.dev \
  --option extra-trusted-public-keys hydra.lab004.dev-1:gPXVaEarmWgIFDuqmpf+9gXetBCC9jxzkZg+CZ8cC+M=
```

Attempt 2 adds `--fallback` and download retries under a 90-minute cap; see `results.json`.

## Commands

- Unit tests (harness, vectors, negative controls): `./check.sh`
- A stage on Modal: `python modal/run_stage.py modal/<stage>.sh <log> [--cpu N --mem MiB --timeout S]`. Needs `MODAL_TOKEN_ID`/`MODAL_TOKEN_SECRET` in the environment.
  - `modal/scion_build.sh`: build Scion, build the probes, run positives, negatives and the control.
  - `modal/pd_probe.sh`: PureDarwin eval and dry-run.
  - `modal/pd_boot.sh`: PureDarwin image and runner build, then a cold and a warm boot classified by `tools/phases.py` with `profiles/puredarwin-arm64-virt-minimal.json`.

Build products stay on the sandbox. No third-party source or binary is committed here.
