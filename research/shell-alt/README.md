# I05-4 shell cross-build

**Blocked before configure** on main 450c7413. There is no shell image or shell
import table. The claim and worker return for [the coordinator-owned
brief](../../first-wave/next/I05-4.md) are on worker/I05-4, PR #434.

Run from the repo root on x86-64 Linux with Python 3, PyYAML, git, clang,
ld64.lld, a native C compiler, make, GNU tar and network for I01.

```sh
# In a shallow clone, fetch the pinned I05-2 verifier and L15-4 interfaces.
git fetch origin e7eaa63b9fc89b5db43ca8c56fb186baa146af18 11a55a129bcd8b9455b5c0d964cffeb07ff916d7
research/shell-alt/check.sh
research/shell-alt/check.sh --provisional
research/shell-alt/build.sh tcsh
research/shell-alt/build.sh dash
```

Each build prints its private scratch directory. Inspect import.log there.
Both build commands currently exit 1 for different reasons.

* tcsh 6.24.13 from astron.com has a BSD-3-Clause grant in Copyright.
  I01 reports 557 failures including LICENSE_UNKNOWN for ma.setp.c.
  Makefile.in includes ma.setp in SHOBJS. Its CMU header imposes separate
  conditions on improvements and export. Applying the root licence to all
  unknown files would conceal these terms. No rejected source is built.
* dash 0.5.12 from Debian's upstream archive passes I01 import and check
  (79 files, tree SHA-256 cc0484130cd4a26138ef419987739c30a09eca75e4122143cbc2211508586d1e).
  COPYING describes BSD-3-Clause and the GPL-2.0-or-later signal generator.
  The spec corrects I01's inherited BSD classification of src/mksignames.c
  using its explicit header. The generated table is linked. Review its
  licensing and host versus Darwin signal numbers before any distribution
  or runtime claim. No permissive-only verdict.
* No runtime/tbd/libSystem.tbd or libsystem_kernel.tbd on this base.
  L04 builds a dylib. Even the unmerged L15-4 pair lacks _malloc
  (dash src/memalloc.c:55) and dyld_stub_binder. The optional check
  expects the real linker to reject the probe on _malloc.

The offline check links an original probe twice with temporary TAPI v4
fixtures. The pinned I05-2 verifier validates thin arm64 macOS MH_EXECUTE,
identifies each undefined symbol's provider by library ordinal and compares
against the supplied exports. The check removes _malloc and forges a row.
The provisional mode also audits the same fixture-linked probe against
L15-4. Neither mode measures a shell or claims a guest run.

After L15-4 and provider coverage land, set DARLING_SYSROOT and DARLING_LD
to absolute paths without spaces for I02's open headers and ld64. Rerun
build.sh. Its untested continuation keeps config.cache, configure.log and
make.log per build, compares the binaries and regenerates imports.json for
verification. No SDK, Mac capture, upstream source or binary in this PR.
