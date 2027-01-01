# L15-4-1-1 · C04 umbrella adoption proposal

Use the five #379 install names in order, then append L06-1. Pass
`-reexport_library` once per image. `reexports.json` (v0) lists the exact
Mach-O names per install name in that order, including weak definitions.
LLVM's `$ld$` version directives are metadata. Whole-image re-exports
cannot filter individual names. The MIG name uses #342's JSON-compatible
escape to keep the provenance scan unambiguous.

`conflicts.tsv` (v0) intersects every direct export with each provider,
independently of the 1,080-name demand map. Both C04 builds use the same
install name. For each row, remove the direct public definition in the
indicated profile and let the named provider own it.

* Route BSD entry points and errno together to libsystem_kernel. Keep
  C04's C `_exit` distinct from POSIX `__exit`. The standard image retains
  only `_exit` and `___chkstk_darwin` directly.
* The protected build adds file wrappers and the compiler division helper.
  Keep `_open` local, route `___open` through the kernel provider and use
  libcompiler_rt for `___udivti3`.
* L06 and L06-1 also both export `_os_unfair_lock_{lock,trylock,unlock}`.
  These are provider/provider overlaps. Coordinate removal from pthread
  before relying on platform as their sole owner.

## Scope and evidence

The experiment hides duplicate exports at link time in scratch. Private
calls can still reach local code. C04 must migrate those calls before
guest adoption, especially the error path. C04 writes an integer at
thread offset 8 while L04 treats that slot as a pointer. They also have
separate fallback storage. Verify failed writes and errno across threads,
both exit paths, initialization and loader order in C04 integration.
No guest or compatibility gate is claimed.

| Undefined names | Stubs.cpp.o | #270 import replay |
|---|---:|---:|
| #342 | 12 | 94 |
| #379 | 9 | 61 |
| Proposed standard | 9 | 55 |
| Proposed protected (separate experiment) | 6 | 42 |
| Standard without platform | 9 | 61 |

All these links still fail. See `evidence.txt` for every remaining name.
Platform supplies six memory calls but no public `_strlen`. The protected
build supplies that and two stream globals. A separate consumer linking
only -lSystem succeeds for each profile's reassigned names.

## Reproduce

Run `research/libsystem-adoption/check.sh` from the repository on Linux
x86-64 with git, curl, CA certificates, Python 3, build-essential, clang,
lld, LLVM 19.1.7 (including llvm-readtapi), CMake 3.29+, Ninja, Perl, ed,
unifdef and libncursesw6. Use unwrapped clang for cross-compilation.
Allow network access and space for #270's pinned Swift and LLVM sources.
The script extracts the commits in check.sh, configures #270 up to its
Core Ninja build and builds only Stubs.cpp.o. To reuse that build, pass
the absolute path to #270's runtime/swift directory. All other inputs,
including the recorded imports, still come from the pins.

The check compares C04 and L06 to #342 with llvm-readtapi, builds L06-1
against the kernel TBD and uses #342's remaining provider interfaces.
It checks load commands, #379's exact umbrella TBD and both undefined
sets at each stage. A fabricated conflict must fail by name. Dropping
platform must restore exactly the six names in the log. To regenerate
the two data files explicitly, run `python3 -IB replay.py ROOT --record`
with the scratch tree prepared as in check.sh. Review any drift.

Original Apache-2.0 tooling and generated interface facts. See
PROVENANCE.json and each pinned input's record for source and license.
