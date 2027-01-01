# I02-1 · Darling userland against L04

Claim for [I02-1](../../first-wave/next/I02-1.md) on worker/I02-1.
Scope is host-side arm64 Mach-O link evidence only. C05 loading and
execution are separate work.

## Result

[Gap table](GAPS.md) · [JSON](gaps.json). Ten links failed with 211
unresolved references across 123 distinct names. Only libsystem_blocks
linked, with flat namespace and undefined symbols explicitly suppressed.
This does not establish a usable closure.

* L04 can start with `_open` (25 E04 apps), `_unlink` (24) and
  `_mach_timebase_info` (19). Nine images require `_mach_task_self_`.
* I04 has 14 distinct private names across 28 imports. Six libraries
  use Darling's TSD fallback, three import `___linux_syscall`, and
  libSystem.B alone has seven private startup and fork hooks. No direct
  mldr or darlingserver-prefixed imports were found.

## Reproduce

Use a disposable Debian trixie container. The build fetches upstream
code and installs its host dependencies. Mount the repository read-only
at /repo and a dedicated writable scratch directory at /out.

```sh
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y git ca-certificates devscripts equivs python3 git-lfs clang lld llvm ninja-build
cd /repo/research/darling-l04
./check.sh
DARLING_APT=1 JOBS=16 ./run.sh /out
RESULTS=/out ./check.sh
```

The offline check uses only Python, Ninja and LLVM 19 including clang,
lld and llvm-readtapi. It builds original arm64 Mach-O providers and
consumers and the real L04. It checks a successful binding and an absent
private symbol, deletes the private entry from both reports, then removes
`_close` from an otherwise working L04 TAPI stub and checks that the old
clean claim fails. The fixtures provide no evidence about Darling.

On a fresh directory, run.sh invokes [I02](../darling-userland/build.sh)
including its submodule lock check and Swift exclusions. tools/ninja adds
the eleven final targets from I02's table to its keep-going build so
unrelated CLI tools are skipped. An existing I02 inventory reuses the
build tree. Keep it mounted at the original absolute path. Both the
producer and verifier check HEAD and the submodule revisions.
With RESULTS set, check.sh verifies the committed snapshot against
the build. run.sh verifies the newly generated reports.

## Reading the reports

`/out/gaps.json` and `/out/GAPS.md` contain one row per final image.
`/out/relink-*/` holds L04, control links, successful outputs and per-link
command logs. Preserve /out/logs for I02 failures.

* Replay the Ninja compiler driver command with a new output path.
  Omit signing and interface updates to leave the control tree intact.
  Check the imports against the built image. Then substitute the L04
  dylib for both final and first-pass kernel paths, including ld64's
  indirect library mappings. Keep all other I02 siblings fixed. A failure
  in libc thus cannot mask an independent libSystem.B result.
* A link result describes only that ld64 invocation. Missing symbols are
  the original kernel imports absent from L04's export trie. A symbol's
  presence says nothing about implementation completeness. Flat lookups
  have no provider ordinal and are not attributed to the kernel.
  Every failed link must agree with ld64's unresolved list. For a
  re-exporting umbrella, references can bind to SELF. Count an extra
  diagnostic only when the symbol is undefined in the control, exported
  by the original kernel and absent from L04. This recovers all eleven
  libSystem.B gaps.
* Private imports use the relinked image when available, otherwise the
  control. They include darling, dserver_, mldr, elfcalls and linux_
  prefixes after leading underscores. The pinned DARLING branches in
  Libsystem init.c and xnu's libsyscall/os/tsd.h identify three extra
  kqueue hooks and sys_thread_get_tsd_base. This is an import audit, so it
  cannot see internal calls, indirect function tables or dlsym strings.
* Rank each list by distinct E04 app IDs across matrix rows with the
  exact Mach-O name, then by name. Zero means no measured direct bind.
  License labels come from I02's I01 scan and confer no clearance.
* verify.py checks kernel attribution independently using nlist ordinals,
  rebuilds L04, replays the links in fresh scratch space and compares all
  rows and Markdown. Link failure is a measured outcome. Missing inputs
  and other build errors stop the experiment.

To verify a separate copy of the reports, run
`python3 -I verify.py /out /path/to/reports` with /usr/lib/llvm-19/bin
on PATH. This permits comparison with a checked-in snapshot without
overwriting the evidence being checked.
