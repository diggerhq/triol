# Tirol

A freestanding ARM64 kernel experiment with a long-term goal of running unchanged macOS command-line binaries. The first commit boots on an ordinary x86-64 Linux machine with QEMU TCG. There are no Apple binaries, guest disks, SDKs, external Rust crate dependencies or privileged VM requirements.

## Boot on Linux

On Ubuntu 24.04 with [rustup](https://rustup.rs/) installed, from the repo root run

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends build-essential git python3 qemu-system-arm
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --target aarch64-unknown-none-softfloat
make boot
```

The kernel prints the following records to the virtual serial port. The runner stops the guest after the final line.

```text
TIROL BOOT
TIROL EL 1
TIROL RAM_MIB 512
TIROL GRANULE_KIB 16
TIROL READY
```

| Command | Use |
|---|---|
| `make doctor` | Record compiler, Cargo, Python and QEMU versions. |
| `make check` | Cross-check both crates for the bare-metal target without linking the kernel. |
| `make test` | Run 12 Rust and five Python host tests without QEMU. |
| `make boot RAM=384` | Link the debug ELF and boot it with 384 MiB. |
| `make smoke` | Verify two RAM sizes, an intentional panic and a CPU lacking 16 KiB page support. Both negative runs must end with their specific errors. |
| `make bench RUNS=20` | Time real source changes, linking and guest startup in a temporary copy. |
| `make verify` | Run formatting, target checks, host tests, four QEMU cases and planning checks. |

## What exists

- [Boot](kernel/boot/README.md) enters EL1, sets up a stack and fatal vectors, clears BSS, checks RAM and PL011 in the device tree, tests 16 KiB page support and waits. The MMU remains disabled.
- [Image](kernel/image/README.md) validates a limited synthetic Mach-O format and returns a segment plan. The kernel does not yet load this image.
- [Runner](qa/runner/boot.py) reads a bounded boot transcript with a timeout. It is intended for this trusted probe. User-mode execution needs the separate challenge protocol.
- [Evidence](docs/evidence/) contains a Linux run and the benchmark samples. See [Linux setup](docs/linux.md) and [language decision](docs/language.md).

**Next milestone** — enable 16 KiB translation, enter EL0, handle a syscall, recover from a user fault and then launch a validated synthetic image. Running a Mac application, Xcode or an App Store package is outside this starter.

## Start parallel work

Read [the roadmap](ROADMAP.md) or the complete [engineering plan](PLAN.md). The coordinator owns root files and the registry. Each worker owns one directory in a separate Git worktree. The dispatcher prepares prompts and records local reservations. It never launches or pays for agents.

```sh
python3 dispatch.py check
python3 dispatch.py ready
python3 dispatch.py prompt A01
```

See [the coordinator instructions](COORDINATOR.md) before reserving work. The 52 tickets include conditional tracks. None has been signed off. After updating planning sources, run `python3 planning/graph.py` and `python3 tools/render_plan.py`. The repository has no public distribution license selected.
