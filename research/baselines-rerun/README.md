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
