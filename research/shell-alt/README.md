# I05-4 • dash 0.5.12 import inventory

[imports.json](imports.json) records 89 imports from a thin arm64 macOS 14
dash executable. C04 exports 4 and L04 exports 18 through the recorded
providers. **67 are missing.** This measures demand only. The strict link
against main 450c7413 fails, including the I07 blocker

```text
ld64.lld: error: undefined symbol: _malloc
>>> referenced by memalloc.o:(symbol _ckmalloc+0x8)
>>> referenced by memalloc.o:(symbol _stalloc+0x5c)
```

## Reproduce

Use x86-64 Linux, LLVM 19.1.7 or 21.1.8 (clang, ld64.lld and llvm-readtapi),
Python 3 with PyYAML, native cc, make, Git, GNU tar and network for I01.
From the repository root, in a path without spaces

```sh
git fetch origin e7eaa63b9fc89b5db43ca8c56fb186baa146af18
research/shell-alt/build.sh dash --verify
```

--verify compares first/inventory.json with the committed imports.json after
checking the strict link gaps. Only the executable SHA-256 is excluded from
this cross-compiler comparison. The pinned verifier still checks the complete
first/imports.json and second/imports.json against their respective binaries.
Omit --verify to measure a changed import set.

Each run builds twice in scratch, compares executables and
tables byte for byte, removes _write and rejects a fabricated row. The
printed directory contains first/src/dash, first/imports.json, first/strict.log,
first/make.log and second/ equivalents. The LLVM 21.1.8 executable SHA-256 was
b18f3193eebe21ae73e602d4e84cdef19baf84e4b18712de324dd71b4e9641ae.

* interfaces.py builds both original providers from the checkout and uses
  llvm-readtapi to generate TAPI v4 interfaces and compare them with the
  dylibs. No TBDs are checked into this base.
* Native configure supplies build rules. profile/ supplies original, partial
  Darwin declarations and explicit feature choices for the target, including
  SMALL without libedit. The native signal generator sees Darwin numbers.
  This Clang/ld64.lld profile uses no SDK. ABI layouts, symbol aliases and
  feature choices have not been validated against a full Darling sysroot.
* inventory.py takes the release Makefile's object list. After a strict link
  failure, only undefined symbol diagnostics are accepted. A scratch copy of
  the C04 interface adds those names and the deferred lazy binder so the
  two-level executable can link. Missing rows therefore have an **assumed
  libSystem provider**. There are no replacement implementations.
* The pinned I05-2 verifier reads the executable's undefined symbols and
  library ordinals. Only the unmodified interfaces determine export status.
  The missing set must match the link gaps. Exported names do not guarantee
  functioning implementations. No execution, distribution or rung-6 claim.

Independent replay against L15-4 gave the identical table. Set D to the
scratch directory printed by build.sh.

```sh
git fetch origin 11a55a129bcd8b9455b5c0d964cffeb07ff916d7
for f in libSystem.B libsystem_kernel; do
    git show "11a55a129bcd8b9455b5c0d964cffeb07ff916d7:runtime/tbd/$f.tbd" >"$D/$f.tbd"
done
research/shell-alt/verifier.sh --tbd "$D/libSystem.B.tbd" --tbd "$D/libsystem_kernel.tbd" \
    "$D/first/src/dash" --verify "$D/first/imports.json"
research/shell-alt/check.sh --provisional
```

The last command runs a separate two-provider probe. Omit --provisional
for the offline fixture-only check with just the pinned I05-2 object.

## Source selection

`research/shell-alt/build.sh tcsh` reproduces 557 I01 failures for upstream
tcsh 6.24.13. Copyright gives BSD-3-Clause, but ma.setp.c in SHOBJS has
separate CMU improvement and export terms. Do not blanket-override them.

Debian's upstream dash archive passes I01 import and check (79 files, tree
cc0484130cd4a26138ef419987739c30a09eca75e4122143cbc2211508586d1e).
COPYING describes BSD-3-Clause plus the GPL-2.0-or-later signal generator.
The spec corrects its inherited BSD label using the explicit header.
The generated table is linked. Review before distribution. Only recipes,
original declarations and derived metadata are committed.
