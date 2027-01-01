# A10-R: PureDarwin prompt rerun with the fixed harness

Reruns A10's pinned PureDarwin ARM64 `image-arm64-virt-minimal` (rev `d475298`) under QEMU TCG: two cold and two warm boots, captured by A10's `tsrun.py` and classified by A10's `phases.classify`, both unmodified. **PureDarwin is a comparator, never a macOS reference.**

## What changed before the first boot

- `profiles/puredarwin-arm64-virt-minimal-r.json`: A10's profile plus one prompt pattern. A10's cold boot got a zsh prompt wrapped in escapes (`ESC[J … # ESC[K NUL… ESC[?2004h`) and followed on the same line by daemon output, so A10's end-anchored patterns missed it. The new pattern needs a prompt character and a space, then only CSI sequences or NUL padding, then the bracketed-paste enable `ESC[?2004h` that the line editor sends when it is ready for a command.
- `tools/classify.py`: calls A10's `phases.classify` with records framed on LF only. A10's `phases.py` CLI splits on CR too (`str.splitlines`), so everything after a CR in a tsrun record is dropped as an untimestamped line and the prompt after zsh's `\r` redraw is never seen. Reported to the coordinator; A10's CLI output is recorded next to each result.
- `tools/emu_startup.py`: emulator-only startup (same runner and image, `-S`, time to QMP greeting), kept separate from guest boot time.

## Commands

- Offline check (vectors, negatives, live tsrun): `./check.sh`
- Build (Nix chroot store, Hydra substituter, `--fallback`): `./run_local.sh build`
- Boot: `./run_local.sh boot <name> <state-dir>`; emulator startup: `./run_local.sh startup <state-dir>`

Cold = fresh state dir (new AAVMF vars), warm = the state dir left by a previous boot. The image is read-only in the store, so QEMU runs it with `snapshot=on` and every boot starts from the same disk.

## Results (2027-01-01, `results.json`, raw logs in `evidence/`)

Host: this thread's machine, x86_64, Linux 7.0, 16 vCPU, no `/dev/kvm`. Target arm64, QEMU 10.2.4 TCG (same store path as A10).

| Run | State | Status | Emulator startup | Firmware (first output) | Kernel | launchd | Prompt | Guest (firmware→prompt) |
|---|---|---|---|---|---|---|---|---|
| cold1 | fresh c1 | pass | 0.78 s* | 0.164 s | 7.06 s | 40.8 s | 56.35 s | 56.19 s |
| warm1 | c1 again | pass | 0.056 s | 0.072 s | 6.53 s | 39.1 s | 52.99 s | 52.92 s |
| cold2 | fresh c2 | pass | 0.057 s | 0.077 s | 6.55 s | 36.1 s | 50.81 s | 50.74 s |
| warm2 | c2 again | pass | 0.056 s | 0.077 s | 6.49 s | 37.6 s | 51.23 s | 51.15 s |

Every run ends `tsrun end reason=stop` on the new prompt pattern: the same zsh redraw A10 saw at 164.8 s (`ESC[7m#ESC[m … \r … ESC[J NUL… # ESC[K NUL NUL NUL ESC[?2004h`). A10's `phases.py` CLI, run on the same logs, reports `fail` with the prompt missing (CR framing, see above); `evidence/phases-a10cli-*.json`.

\* cold1's startup was not measured before its boot (argument bug in `run_local.sh startup`, fixed before warm1); `startup-cold1-post.json` was taken after the series. `startup-matrix.jsonl` (fresh and reused state dirs, twice) gives 0.056–0.065 s, so the 0.78 s is a host-cache outlier. Emulator startup is at most 1.5% of the guest boot.

Notes
- Build: image 46 s, runner 131 s with Hydra + `--fallback` (27 paths copied, 22 drvs built for the image). The first build attempt failed before building anything: `cannot set host name: Operation not permitted` (Nix sandbox in a chroot store; this container blocks sethostname). `run_local.sh` now runs Nix as mapped root in a user namespace with `sandbox = false`, as A10 did on Modal.
- The image has A10's store path but different bytes (`921ba96c…` vs A10's `f248ea2b…`): the image derivation isn't bit-reproducible.
- Not tested: whether the prompt accepts input (tsrun's stdin is /dev/null).
