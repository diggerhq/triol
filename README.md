# Tirol

Tirol is an open-source operating system with an original Rust kernel, built to run unmodified macOS apps, from command-line tools to full desktop apps. It boots in QEMU on any Linux machine today, with native cloud boots next: Azure is in progress, and EC2 may follow.

Tirol implements the interfaces Mac programs expect. It uses open-source components including Apple's objc4 and math routines from musl. Tirol is independent of Apple.

The [experimental shell demo](examples/bash/README.md) runs **GNU Bash 3.2** from [Darling](https://darlinghq.org/) with Darling userland libraries on the Tirol kernel. Thanks to both projects and their contributors. See [credits and upstream licences](CREDITS.md) for component authors, notices and sources.

![Tirol boot screen in QEMU](kernel/bootscreen/evidence/screen-clean-512.png)

## Where it stands

Running full Mac desktop apps is the goal, not the current state. Progress is measured on the [milestone ladder](plan/v2/PLAN.md#0-milestone-ladder), where each rung is a recorded demo graded by an evaluator who did not write the code.

| Rung | Demo | Status |
|---|---|---|
| 1 | Tirol boots with a logo in QEMU | Done (screenshot above) |
| 2 | G1: a synthetic Mach-O program runs in user mode, exits, faults safely and a fresh process starts | Graded: pass ([recording](qa/gates/raw/g1.cast)) |
| 3–6 | A Mac-built C program, jq, Darling's libSystem tools, an interactive shell | Next |
| 7–18 | Objective-C and Swift tools, a window on screen, AppKit, third-party Mac apps, a desktop session | Planned |
| Azure | Native boot on an Azure Arm64 VM (UEFI, ACPI, VMBus, VHD image) | In progress |

The full plan is in [plan/v2](plan/v2/PLAN.md). Tirol is licensed under [Apache-2.0](LICENSE); reused open-source components keep their upstream licences.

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

## Start parallel work

Read [the roadmap](ROADMAP.md) or the complete [engineering plan](PLAN.md). The coordinator owns root files and the registry. Each worker owns one directory in a separate Git worktree. The dispatcher prepares prompts and records local reservations. It never launches or pays for agents.

```sh
python3 dispatch.py check
python3 dispatch.py ready
python3 dispatch.py prompt A01
```

See [the coordinator instructions](COORDINATOR.md) before reserving work. After updating planning sources, run `python3 tools/render_plan.py`.
