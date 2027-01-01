# L15-4-1 · libSystem.B link inventory (v0)

Use `reexports.txt` in order. For each install name pass
`-reexport_library <path-to-built-dylib>` to C04's ld64.lld invocation.
The path points to the local file with that install name. See
`check.py:umbrella` for the link and LC_REEXPORT_DYLIB verification.
For link-only use, install `reexports.tbd` as libSystem.B.tbd with
libSystem.tbd pointing to it alongside the five matching L15-4 TBDs.
Keep C04's six direct exports. Check overlapping definitions of ___error,
__exit, _getpid and _write before guest adoption. This measures symbol
resolution only, including traps. No guest behavior or load order was tested.

## Reading owners.tsv

Each Mach-O spelling has a single Darwin routing target or a reason for
unknown. The inputs are E04's exact /usr/lib/libSystem.B.dylib matrix rows
(990), I02-1's missing symbols across all consumers (123 distinct) and
L15-4's missing_in_replay (94). Their union is 1,080 names.

* Darwin attribution is an engineering estimate. The basis column records
  E04 family routing (L05 is its libc fallback), pinned provider matches,
  I02-1's kernel gap classification or API overrides. For example the Libc
  alias list, crt_externs and libplatform source families in #270's pinned
  OSS trees distinguish platform primitives from C wrappers. No Darwin
  binary or SDK was inspected. Private and Darling-only gaps include 19
  unknowns. Ticket/path are the proposed integration owners from planning,
  including future work. L02 is the proposed contact for libmacho.
* exported_by is the measured set across nine pinned Tirol images. A dash
  means absent from this set. Use the image paths in owners.py and source
  pins in prepare.sh for the actual builder. C04 builds libSystem.B in
  runtime/libsystem, R01 builds libobjc.A in runtime/objc and L08 builds
  both C++ libraries, libcompiler_rt and libunwind in runtime/llvm-rt.
  L06 currently exports unfair locks assigned to L06-1.
* The test rebuilds and checks each dylib against L15-4's SHA-256 and
  llvm-readtapi comparison, then regenerates every row with llvm-nm.
  A false _getline export must be rejected by name.

## Reproduce

Run `./check.sh` here on Debian trixie x86-64 with git, ca-certificates,
curl, build-essential, clang, llvm, lld, libc++-19-dev, cmake, ninja-build,
perl, ed, unifdef, libncursesw6 and python3. Requires network, Git access to
the pinned commits and scratch space for Swift and LLVM. Uses LLVM 19.1.7.
The default run stages a temporary tree and uses #270's build through CMake
configuration, then builds just the Ninja Stubs.cpp.o target. For separate
builds use absolute paths and run

```sh
./prepare.sh "$D"
export PATH=/usr/lib/llvm-19/bin:$PATH
./build.sh "$D"
# S is #270 runtime/swift with work/build-core and the compiled Stubs.cpp.o.
./check.sh "$D" "$S"
```

See evidence.txt. The unmodified #342 relink.py --minimal drops from 12
undefined names to 9. Stubs.cpp.o has no math imports (llvm-nm -uj).
Removing math therefore leaves 9. A separate arm64 object referencing the
18 math imports alongside Stubs.cpp.o changes 9 to 27 on removal. The
unmodified replay.py also goes from 61 to 79. Removing pthread restores
all three missing names on the original minimal case. These remain failed
links with checked diagnostics.

Original Apache-2.0 scripts. Generated data records interface facts from
the pinned project inputs. No third-party sources or binaries included.
See the predecessor provenance records for the underlying builds.
