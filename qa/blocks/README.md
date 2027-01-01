# L09-1 · Linux Blocks ABI checks

The host suite targets Clang's [Block Implementation Specification](https://clang.llvm.org/docs/Block-ABI-Apple.html)
on LP64 Linux. It checks compiler-emitted literals against Tirol L09
[#225](https://github.com/diggerhq/triol/pull/225) at
`09fd480fe6d43aafa2a3864f19c342f22b3fcf85`. Heap class, low-bit reference
counts and the RR2 callback interface are additional L09 conventions.
This is host evidence only. No Mac comparison or guest execution.

Original tests under Apache-2.0. No external runtime, SDK or source imported.
