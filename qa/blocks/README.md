# L09-1 · Linux Blocks ABI checks

The host suite targets Clang's [Block Implementation Specification](https://clang.llvm.org/docs/Block-ABI-Apple.html)
on LP64 Linux. It checks compiler-emitted literals against Tirol L09
[#225](https://github.com/diggerhq/triol/pull/225) at
`09fd480fe6d43aafa2a3864f19c342f22b3fcf85`. Heap class, low-bit reference
counts and the RR2 callback interface are additional L09 conventions.
This is host evidence only. No Mac comparison or guest execution.

Original tests under Apache-2.0. No external runtime, SDK or source imported.

## Replay from the repository root

Requires Python 3, Git, Clang with `-fblocks`, libc and a GNU-compatible
linker with `--wrap`. In a shallow checkout fetch the pin first.

```sh
git fetch --no-tags --depth=1 origin 09fd480fe6d43aafa2a3864f19c342f22b3fcf85
qa/blocks/check.py
```

The runner reads three blobs from the pinned Git object into a temporary
directory. It compiles one fixture without L09 private definitions. The
fixture checks LP64 headers, descriptor sizes, signatures, heap counts,
captured blocks surviving stack return and shared mutable storage.
An NSObject-annotated pointer exercises the RR2 hooks without ARC or an
Objective-C runtime. Linker wrappers count Clang's byref helper calls and
forward them to L09. Allocation counters delegate to host malloc/free.

The baseline must exit zero. The two expected FAIL lines in `vectors.json`
are required, including exact status and empty stderr. L09's leak switch
skips byref release, leaving one live allocation and no destroy call.
Changing only the temporary runtime header's helper bit from 25 to 26
makes the first object copy miss its retain. A crash fails the run.
