# tirol-image

A05 starter for validating a project-defined, synthetic Mach-O subset. This crate is independent of the boot ELF. It does no mapping or execution. It is suitable for fast host-side iteration.

From the repository root, run

```sh
cargo test --locked --manifest-path kernel/image/Cargo.toml
cargo check --locked --manifest-path kernel/image/Cargo.toml --target aarch64-unknown-none-softfloat
```

## v0 input contract

- Thin, little-endian, 64-bit arm64 executable, CPU subtype zero. The only optional header flag is MH_NOUNDEFS. Reserved word zero.
- One to eight 72-byte LC_SEGMENT_64 commands. No sections or segment flags. Require 16 KiB alignment of VM address, VM length and file offset. File length can be shorter than VM length, including zero. Every VA must be at least 16 KiB and the exclusive upper bound is 2^47. Aggregate mapped length at most 64 MiB. These are conservative project limits.
- Initial protection must be a subset of maximum RWX protection. Even the maximum cannot combine write and execute. Copy each segment into private backing. Never alias input file pages as mutable executable data.
- Exactly one LC_UNIXTHREAD with ARM_THREAD_STATE64 flavor 6 and 68 32-bit words. Only the PC is consumed. The address must point to four aligned, initialized, executable bytes outside the header and commands. All other user state is the launcher's responsibility.
- The static profile rejects all other commands, including LC_MAIN and dependency declarations. No claim of compatibility with normal dynamically linked Mac binaries or code signature validation.

Use the same immutable bytes for planning and copying. Before mapping, the task launcher must independently check the planned regions against its real address width, reserved pages, allocation budget and stack layout. A validated plan never authorizes execution by itself.

## Evidence still needed

The inline tests build small local examples. Separate A04 and B04 work must cross-check independently produced fixtures and an external Mach-O reader. The full launch path remains separate work.

Layout references for human review include [LLVM Mach-O structures](https://github.com/llvm/llvm-project/blob/main/llvm/include/llvm/BinaryFormat/MachO.h), [LLVM command numbers](https://github.com/llvm/llvm-project/blob/main/llvm/include/llvm/BinaryFormat/MachO.def) and [the XNU arm thread-state definitions](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/arm/thread_status.h). The implementation uses original code. Keep future profile revisions and corpus provenance explicit.
