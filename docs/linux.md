# Linux development and CI

Build and run the kernel on ordinary x86-64 Linux. QEMU system emulation supplies a virtual ARM64 board. Linux stays on the host and Tirol owns the guest exception vectors and serial port. No macOS guest is involved. The same setup can run inside an unprivileged CI job with the QEMU binary and sufficient memory and CPU time.

## Execution lanes

| Lane | What runs | What the result establishes |
|---|---|---|
| Any developer Linux host | Native tests for the device tree, Mach-O validation, boot runner and dispatch queue | Fast feedback on portable code. Still cross-check both Rust crates for the target. |
| x86-64 Linux with QEMU TCG | ARM64 ELF on one virtual CPU with emulated hardware | Early boot, then synthetic G1 and C06 tests as they become available. No KVM, nested virtualization or Apple hardware required. |
| ARM64 Linux with KVM, later | Same guest on a compatible ARM host with hardware acceleration | A separate performance and isolation experiment. Recheck exception level, CPU features, granule, memory map and all test outcomes before comparing speed. |
| Authorized reference Mac | A frozen native build and unchanged target CLI with the same inputs as Tirol | Comparison evidence for G2 and G3. Check the terms for each tool and binary. Keep Apple SDKs and frameworks off the Linux starter. |
| Selected physical laptop, later | Firmware handoff, storage, display, input, power management, install and recovery | Physical hardware evidence for G5. QEMU virt does not model a commodity laptop. An x86 laptop also needs another ISA port or translation to run ARM64 workloads. |

## Set up a builder

Use Linux, Python 3.10 or newer, GNU Make, Git, a native C toolchain for host builds and [rustup](https://rustup.rs/). On Ubuntu 24.04 install the packages below. Other distributions should supply `qemu-system-aarch64` with a `virt-8.2` machine. Run these commands from the repository root once rustup is on PATH.

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends build-essential git python3 qemu-system-arm
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --target aarch64-unknown-none-softfloat
make doctor
qemu-system-aarch64 -machine help | grep -F virt-8.2
make verify
```

The Makefile uses locked, offline Cargo builds once the toolchain is installed. The linker ships with Rust. The default guest uses 512 MiB RAM. The normal runner never requests a network interface, writable disk, host mounts or access to `/dev/kvm`. No Mac, Xcode, cross-GCC, GUI, Docker daemon or Nix installation is needed for the starter.

**Reproduction profile.** The starter was exercised on x86-64 Linux with Rust 1.90.0, Python 3.12.16, QEMU 10.0.13 from Debian, the versioned `virt-8.2` board, TCG and `-cpu max`. The board version and the emulator release are separate. A distro package can change the modeled CPU even with the same board name. The included GitHub Actions workflow is a portable smoke check. Lock the CI image digest and package revisions for formal gate evidence. Capture `make doctor`, the command, the kernel hash and the transcript on each builder.

## Daily loop

- A parser or boot-library edit can run `make test` with no guest. Run `make check` for the freestanding target.
- For a kernel edit use `make boot`. The ELF lives at `build/kernel/aarch64-unknown-none-softfloat/debug/tirol-boot`. On a healthy run the host observes the device-tree size and page capability before stopping the waiting guest.
- For integration run `make smoke`. Expect READY at 256 and 512 MiB, PANIC for a separate forced-panic build and FAIL GRANULE on an emulated Cortex-A53. That final failure is a required negative control. See `docs/evidence/smoke.txt`.
- Before a merge use `make verify`. The synthetic planning rehearsal runs in a temporary checkout and never accepts real tickets. The GitHub Actions job executes the local commands without a privileged runner.
- If machine selection fails, check `qemu-system-aarch64 -machine help`. For exploration use `TIROL_MACHINE=virt make boot`. Treat the result as a different profile. Override the executable with `QEMU=/path/to/qemu-system-aarch64 make boot`.
- The runner times out after ten seconds and bounds both serial and diagnostic output. A manual QEMU command keeps waiting after READY. For instruction debugging, add `-S -gdb tcp:127.0.0.1:1234` to the manual command on an isolated machine and attach a suitable debugger to the paused guest. Keep the debugger port private.

## Parallel agent setup

The coordinator starts from one clean clone. For the initial 12 reservations run the following once in Bash. The destination directory and branches must be new. Each task gets an independent checkout and local incremental build directory.

```sh
set -eu
base=$(git rev-parse HEAD)
python3 dispatch.py batch --slots 12 --out ../wave-01
for prompt in ../wave-01/*.md; do
    id=$(basename "$prompt" .md)
    git worktree add -b "worker/$id" "../tirol-$id" "$base"
done
```

Send each worker its matching prompt and worktree. To start only four agents, replace the batch line with `python3 dispatch.py batch --slots 4 --only A01 A03 A06 A12 --out ../wave-01`. Use one controller for reservations. Reuse the same worktree for subsequent edits to keep incremental builds warm. If setup is interrupted, inspect `git worktree list` and `python3 dispatch.py status` before continuing. The dispatcher does not enforce filesystem access controls.

## What still needs evidence

A01 must hand off reserved ranges and a challenge page. A05 must publish independent validation vectors. A08 must implement the integrated T0 protocol and reject stale challenges. None of these tasks can pass on the five boot records alone. G1 needs real EL0 transitions, separate address spaces, controlled faults, process cleanup and an independent replay. G2 needs the same executable bytes on a reference Mac. P04 moves acceleration, latency and isolation tests onto compatible ARM64 hardware.

Technical references include the [QEMU Arm virt manual](https://www.qemu.org/docs/master/system/arm/virt.html), [system emulation overview](https://www.qemu.org/docs/master/system/introduction.html), [Rust freestanding target notes](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) and [Ubuntu package details](https://packages.ubuntu.com/noble/qemu-system-arm).
