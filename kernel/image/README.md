# tirol-image

A05 starter for validating a project-defined, synthetic Mach-O subset. This crate is independent of the boot ELF. It does no mapping or execution. It is suitable for fast host-side iteration.

From the repository root, run

```sh
cargo test --locked --manifest-path kernel/image/Cargo.toml
cargo check --locked --manifest-path kernel/image/Cargo.toml --target aarch64-unknown-none-softfloat
```

or the full A05 check (fmt, stale-vector check, host tests, no_std target check, adapter agreement):

```sh
kernel/image/check.sh                          # everything below except the optional parts
A04_DIR=<dir of A04 *.macho> kernel/image/check.sh   # also plan A04 artifacts
MUTATE=1 kernel/image/check.sh                 # also the mutation sweep
```

## Vectors and adapter

- `vectors/gen.py` builds every input from explicit field values and states each expected result by hand from the contract below. It shares no code with the parser or its inline tests. `vectors/v0.json` (hex input, `expect` = plan or error) and `vectors/v0.txt` (the same data, one line per vector, replayed by the inline `independent_vectors` test so `make test` covers it) are generated; `gen.py --check` fails when they are stale.
- Plan JSON (v=0): `cpu` (hex), `image_kind`, `entry_kind`, `pc` (hex), and `segments` with `file_offset`, `file_size`, `va`, `memory_size` as lower-case hex and `initial`, `maximum` as RWX bits (R=1, W=2, X=4). Errors are `{"err": <name>}`, with `cmd` (hex) for `UnsupportedCommand`.
- `examples/plan.rs` is the host adapter for A04 artifacts: `cargo run --example plan -- FILE...` prints one record per file in the same shape; exit 0 only if every file planned. `vectors/check_adapter.py` requires it to agree with every vector.
- `vectors/mutate.py` disables each of 27 parser checks in a scratch copy and requires the vectors to fail for each.
- Coverage: truncation, integer limits (u32/u64 maxima, 2^47, 64 MiB), wrong CPU/subtype/magic, overlapping pages, W+X, permission subsets, entry outside initialized executable bytes, file size larger than memory size, unknown required and optional commands, dynamic flags, filetypes and commands. Inline tests add a 200k-input pseudo-random no-panic sweep.

## v0 input contract

- Thin, little-endian, 64-bit arm64 executable, CPU subtype zero. The only optional header flag is MH_NOUNDEFS. Reserved word zero.
- One to eight 72-byte LC_SEGMENT_64 commands. No sections or segment flags. Require 16 KiB alignment of VM address, VM length and file offset. File length can be shorter than VM length, including zero. Every VA must be at least 16 KiB and the exclusive upper bound is 2^47. Aggregate mapped length at most 64 MiB. These are conservative project limits.
- Initial protection must be a subset of maximum RWX protection. Even the maximum cannot combine write and execute. Copy each segment into private backing. Never alias input file pages as mutable executable data.
- Exactly one LC_UNIXTHREAD with ARM_THREAD_STATE64 flavor 6 and 68 32-bit words. Only the PC is consumed. The address must point to four aligned, initialized, executable bytes outside the header and commands. All other user state is the launcher's responsibility.
- The static profile rejects all other commands, including LC_MAIN and dependency declarations. No claim of compatibility with normal dynamically linked Mac binaries or code signature validation.

Use the same immutable bytes for planning and copying. Before mapping, the task launcher must independently check the planned regions against its real address width, reserved pages, allocation budget and stack layout. A validated plan never authorizes execution by itself.

## Evidence still needed

The A04 payloads plan through the adapter; this does not prove they run. B04 must still cross-check an external Mach-O reader, and the full launch path remains separate work.

Layout references for human review include [LLVM Mach-O structures](https://github.com/llvm/llvm-project/blob/main/llvm/include/llvm/BinaryFormat/MachO.h), [LLVM command numbers](https://github.com/llvm/llvm-project/blob/main/llvm/include/llvm/BinaryFormat/MachO.def) and [the XNU arm thread-state definitions](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/arm/thread_status.h). The implementation uses original code. Keep future profile revisions and corpus provenance explicit.
