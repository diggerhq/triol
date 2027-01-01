# packaging/image: Tirol system image and `tirol run` (Z01)

Builds a versioned, reproducible Tirol system image and boots it under QEMU on a Linux host to
check an app bundle from a host path. Status and claim boundary: see "What this is not".

## Commands

```sh
packaging/image/tirol build                      # -> build/z01-image/tirol-<VERSION>.img + .json
packaging/image/tirol verify build/z01-image/tirol-0.1.0.img
packaging/image/tirol run packaging/image/tests/Hello.app        # exit 3 today (see below)
packaging/image/check.sh [--qemu]                # unit tests; --qemu adds repro + boot scenarios
```

Needs the toolchain from `rust-toolchain.toml` with `aarch64-unknown-none-softfloat`, Python 3
(standard library only) and, for `run`, `qemu-system-aarch64` with the `virt-8.2` machine.
Everything is built offline (`--offline --locked`); no network access.

`tirol run` exit codes: 0 app ran, 1 the guest refused something (`Z0 FAIL`), 2 usage or host
environment (including `--vmm crosvm`, which is not implemented), 3 image and bundle verified but
`app_launch` is `T0 UNSUPPORTED`.

## Image

The image is a TWV1 base volume (format and reader from `drivers/virtio`, F09) with three entries:

- `kernel`: the boot checker (`guest/`), a bare aarch64 ELF loaded by QEMU `-kernel`.
- `manifest`: a TSM1 text manifest of the system tree.
- `tree`: the system files concatenated in manifest order.

TSM1 (v=0): `TSM1 v=0`, `kind system|bundle`, `version X`, `exec <path>` (bundles),
`file <sha256> <size> <644|755> <path>`, `link <path> <target>`, `end <files> <links> <bytes>`.
Paths are sorted bytewise, restricted to `[A-Za-z0-9._+-/]`, no `.`/`..`, at most 200 bytes;
symlinks must resolve inside the tree. Modes are normalised to 644/755, so mtimes, owners, umask
and input order do not reach the image.

The SHA-256 of the system manifest is compiled into the kernel (`TIROL_IMAGE_ROOT`) and is the
trust anchor: at boot the guest checks the volume's payload digests, the manifest against the
anchor, every file's size and digest against the manifest, and that the four required classes
(`usr/lib`, frameworks, services, shell) are present. A bundle is staged as a TWV1 input volume
(`manifest` kind bundle + `tree`), checked the same way, and its `CFBundleExecutable` must be a
64-bit arm64 (not arm64e) `MH_EXECUTE` Mach-O.

Inputs come from a pinned list (`tests/inputs.stub.json`): each file has a sha256 pin, a role
and a provenance record (name, origin, license, notices). The builder refuses unpinned, unrecorded
or misplaced inputs, writes each record to `usr/share/tirol/provenance/<name>.json` and collects
notices into `usr/share/tirol/NOTICE`.

### Reproducibility

The kernel is built from a throwaway Cargo workspace holding copies of `guest/` and
`drivers/virtio`, through `tools/rustc-remap`, which remaps the stage, target and Cargo home
paths. Both are needed: Cargo hashes a path dependency outside the workspace by its absolute path
(and hashes `RUSTFLAGS`, so remaps cannot go there), and panic locations embed source paths.
Tested by `tests/scenarios.py`: two checkouts at different paths, one with scrambled mtimes and
modes, produce the same image bytes.

## Serial records

```
Z0 BOOT <version> <manifest root>
Z0 SYSTEM ok files=N links=N bytes=N usr-lib=N framework=N service=N shell=N
Z0 BUNDLE ok <bundle manifest sha256> exec=<path> bytes=N
T0 UNSUPPORTED 1 app_launch
Z0 FAIL <system|bundle> <what>          e.g. "system file <path>", "system Root", "bundle exec <path> CpuType"
Z0 OFF
```

The host (`tirol run`) accepts only that exact sequence, with the bundle hash it staged, and
checks the image file is unchanged afterwards. QEMU runs with TCG, `-cpu max`, 512 MiB,
read-only raw drives, no network and no host filesystem.

## Evidence (`evidence/`)

`results.json` and `serial-*.txt` from `check.sh --qemu`; `build-a.json`/`build-b.json` are the
two reproducibility builds; `versions.txt` the host toolchain.

| Case | Expect | Seen |
|---|---|---|
| repro-bit-identical | same image from two paths | `c80bfc3f…` both |
| run-hello | boot + bundle verified, launch unsupported | exit 3 |
| neg-modified-framework | one framework byte changed | `Z0 FAIL system file …/AppKit` |
| neg-consistent-tamper | file and manifest both changed | `Z0 FAIL system Root` |
| neg-raw-flip | byte flipped under the volume digest | `Volume(PayloadDigest)` |
| neg-bundle-x86 | x86_64 executable | `bundle exec … CpuType` |
| neg-crosvm | crosvm requested | exit 2 |
| control-no-file-check | checker built without file digests | modified framework passes (so the check is what catches it) |

## What this is not (stubs and unknowns)

- The system inputs are text stubs (`tests/stubs`): no real `libSystem`, frameworks, `launchd`
  or shell exist yet. They are replaced by L03 (libraries/frameworks), Y01 (launchd, PR #194 held)
  and a shell ticket; the input list format does not change.
- The kernel is a boot checker, not the Tirol kernel: no MMU, no loader. Launching the
  executable is `T0 UNSUPPORTED app_launch` until the Mach-O launcher is wired into the image.
- The G8 app does not exist, so "`tirol run` launches the G8 app" is blocked.
- `--vmm crosvm` is not implemented (exit 2).
- Depends on F09 `drivers/virtio`, which is on main but not yet accepted.
