# Language decision and build latency

Use stable Rust with `no_std` for the kernel, small AArch64 assembly routines for CPU entry and Python for host orchestration. Keep the kernel ABI explicit. A new language can participate in a separate tool or prototype without changing the boot and VM contracts.

## Why Rust is the default

[Rust provides a bare-metal ARM64 target](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) with a soft-float calling convention. The prototype builds with a stock compiler, its bundled linker and our own linker script. Safe Rust handles image and device-tree parsing. Hardware access uses narrowly scoped unsafe operations. Memory mappings, aliasing, interrupt lifetimes and assembly boundaries still require review. Deliberately defer SIMD and floating-point context handling.

The candidate evaluated here is [Anomaly's Blood](https://github.com/anomalyco/blood). Its maintainers describe it as early pre-alpha and identify gaps in ownership checking. Its [documented targets](https://github.com/anomalyco/blood/blob/dev/docs/targets.md) include several hosted ARM64 environments. I found no supported freestanding ARM64 kernel target in that list. A Linux ARM64 executable normally expects an operating system to exist. Tirol has to start before any such environment exists.

Blood's fast incremental checker is relevant for agent feedback. Kernel work also needs object generation, linking, guest startup and an observable result. In the project's [provisional compile-scale measurements](https://github.com/anomalyco/blood-benchmarks), one synthetic leaf-body change took 77.84 ms to check in Blood and 541.2 ms with Cargo. The related development builds took 9,480 ms and 742.9 ms respectively. These are small samples of a synthetic million-line workload with differing build settings. They cannot predict Tirol's performance. No Blood port was built for this comparison.

## Baseline from the actual repository

Run `make bench RUNS=20`. The script copies just `kernel/boot` into a temporary directory, uses a fresh target directory and times a clean debug build. After an initial boot it alternates an unchanged Cargo build with a real edit to a serial string, a debug build and a new QEMU process. The harness checks the new marker each time, so a stale ELF fails. The complete loop includes stopping the waiting guest. Toolchain installation and host unit tests are excluded.

| Measurement | x86-64 Linux, Rust 1.90.0, QEMU 10.0.13 |
|---|---:|
| Clean boot crate build, one sample | 1,692 ms |
| Warm unchanged build, median of 20 | 64 ms |
| Single-line edit through link, median of 20 | 230 ms |
| Same edit through verified serial output and shutdown, median of 20 | 325 ms |

See `docs/evidence/boot-bench.json` for raw samples. These figures cover the tiny dependency-free boot crate on one host. The image parser is separate. Expect different times for a larger kernel, shared interface edits or a heavily subscribed runner. The table reports observations, never a CI timing threshold.

## Keep the loop fast as the project grows

1. Separate independently testable logic from board-specific startup. Keep a small dependency graph, one build directory per agent worktree and a stable crate boundary around shared types. Avoid generators that touch unrelated files every build.
2. Keep [development incremental compilation](https://doc.rust-lang.org/cargo/reference/profiles.html#dev) enabled. Use `make check` for target feedback and `make boot` for the linked kernel. Run the full suite at integration. Time clean builds, local edits and high-fanout changes separately.
3. At G1, add timed edits to the mapper and trap handler. At C06 include the loader. Track median and tail latency on one named builder with the same cache policy. Use Cargo timings to identify expensive crates before changing the toolchain.
4. If comparing Blood, start with a separate host-side image inspector. Before reconsidering the kernel, require a reproducible bare-metal ELF, linker and assembly integration, a runtime dependency audit, passing boot and fault tests, and a faster equivalent edit-to-guest benchmark. Measure ownership diagnostics and debugging quality alongside speed.
