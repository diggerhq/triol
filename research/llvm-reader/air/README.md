# Isolated Indium LLVM coverage

Start with the [existing reader build](../README.md) and a checkout of
darlinghq/indium at 27ca5c6ce766a32d1ec32c130eda2654a2be89e5. Run from
research/llvm-reader. The script checks the digest of the dynamic LLVM
declarations. Keep the same compiler environment and scratch directory B.
Use the standard B/src layout. Run one Ninja invocation at a time in B.

```sh
python3 -IB air/build.py "$B" "$INDIUM" -j 2 --pass-frontier
python3 -IB link.py "$B" --air --test-imports
# Only on the SDK machine, using the same trusted guest dylib tree as the reader
python3 -IB link.py "$B" --air --sdk "$SDK"
```

Everything new goes under B/air except the incremental CMake object targets
under B/build. The original archive, fixtures, client and signed artifacts
remain unchanged. Never stage a sizing image. The optional SDK command uses
the existing strict linker with separate client and provider omission
expectations. It writes B/air/strict, including provider.txt for any gaps,
bindings.txt, initializers.txt and the client probe on success.

The header declares 194 lazy entry points. Iridium also requests
LLVMGetVersion during startup. Of these 195 names, 14 overlap the original
18-export client. The first missing call in AIR function construction is
LLVMCreateMemoryBufferWithMemoryRange in src/iridium/air.cpp at line 2120.
The reader client used the copying variant.

| ARM64 sizing profile | Exports | File bytes | Undefined names | Initializers |
|---|---:|---:|---:|---:|
| Reuse existing archive with Indium roots | 187 | 1,951,376 | 94 | 21 |
| Add Target.cpp | 190 | 1,951,568 | 94 | 21 |
| Include writer and module linker | 192 | 2,572,176 | 121 | 28 |

Counts are diagnostic, with no guest providers. The last row occupies 157
mapped 16 KiB pages. Strict linking also expects the libSystem binder.
The native control checks packed and unpacked struct layout, links a module
into an empty destination and verifies the return value after a bitcode
round trip. A second native run also invokes both pass pipelines requested
by air.cpp on this small fixture. Success is 37. The ARM64 client exercises
the first control only. Its 24 names are pinned in client.txt.

The remaining calls are LLVMCreatePassBuilderOptions, LLVMRunPasses and
LLVMDisposePassBuilderOptions. The optional pass experiment compiles just
PassBuilderBindings.cpp and PassBuilder.cpp beyond the 192-export case,
then requires a provider-free link failure. The 958 unresolved names in
passes.missing include LLVM internals and system imports. This is an
intermediate dependency count, not an SDK gap count. No pass image is
produced. Neither control tests actual AIR translation or GPU behavior.
