# Darling private imports

Claim for [L04-2-1](../../first-wave/next/L04-2-1.md) on worker/L04-2-1.
Link scope only. Inputs are I02-1 f68c3c84446db38357bfa8bacf2b30060ab07f58
and L04-2 f8240ddce06d35a904e6fde3f7a890c116bf2394 (#372).

## Scope

[choices.tsv](choices.tsv) lists every Mach-O name, action, source witness
(relative to Darling's src/external) and rationale. The implementation is
original Apache-2.0 assembly. No third-party source, SDK or binary is included.
Reference facts come from the DARLING branches and libraries locked by
[I02-1](https://github.com/diggerhq/triol/tree/f68c3c84446db38357bfa8bacf2b30060ab07f58/research/darling-userland)
at Darling 2e20fd3dfb6c93ffa52a38288c779be77bd256a0. In particular:

- xnu/libsyscall/wrappers/_libkernel_init.c separates the host table from
  the four native arguments. Only the native callback table reaches L04-2.
  The adapter tail-calls the provider without changing SP, LR or x18.
- In xnu/darling/src/libsystem_kernel/emulation/src/xnu_syscall/bsd/impl,
  kqueue/kqueue.c supplies weak fallbacks without libkqueue. Tirol uses
  the ordinary kernel queue, with no reserved host FD range. It has no
  Linux registry to lock across fork, hence the five void returns. The
  close callback must return false or unistd/close.c skips native close.
  xnu/libsyscall/mach/mach_init.c already returns zero in the parent.
  The host-block result follows linux_premigration/elfcalls_wrapper.c
  when the ELF callback is absent.
- xnu/libsyscall/os/tsd.h defines both disabled offset sentinels and the
  native masked TPIDRRO_EL0 read. This assumes Darwin TSD is installed.
  There is no shared writable fallback page. An unset base traps.
- Numeric actions load x16 then issue svc #0x80 for an unknown BSD
  selector (T0 UNSUPPORTED, bsd_60000 through bsd_60011). A BRK stops
  normal return on ENOSYS. No guest serial output or Linux forwarding.
  Disabling rseq exposes getcpu to this trap. xnu/libsyscall/wrappers/
  work_interval.c keeps local state for six operations and sends three
  phase reports to darlingserver. There is no instance lifecycle here,
  so all nine trap, including the void mutators.

## Check

With LLVM 19 on PATH and #372 present, run from the repository root:

```sh
export PATH=/usr/lib/llvm-19/bin:$PATH
python3 -I runtime/darling-compat/check.py
```

This builds L04-2 in temporary storage. It checks every linked entry,
both 64-bit values, a synthetic address consumer, dropping nanosleep and
misclassifying kqueue_close. To keep a dylib, run
`runtime/darling-compat/build.sh /path/to/libsystem_kernel.dylib /tmp/compat`.

## Full replay

Prepare an empty scratch tree on the host. Keep the inputs read-only.

```sh
scratch=$(mktemp -d)
mkdir "$scratch/repo" "$scratch/out"
git archive f68c3c84446db38357bfa8bacf2b30060ab07f58 research/darling-userland research/darling-l04 research/v2-demand/matrix.tsv | tar -xC "$scratch/repo"
git archive f8240ddce06d35a904e6fde3f7a890c116bf2394 runtime/libsystem_kernel spec | tar -xC "$scratch/repo"
docker run --rm -v "$scratch/repo:/repo:ro" -v "$scratch/out:/out" \
  -v "$PWD/runtime/darling-compat:/compat:ro" debian:trixie-slim sh -ec '
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y --no-install-recommends git ca-certificates devscripts equivs python3 git-lfs clang lld llvm ninja-build
  DARLING_APT=1 JOBS=16 /repo/research/darling-l04/run.sh /out
  export PATH=/usr/lib/llvm-19/bin:$PATH
  python3 -I /compat/replay.py /repo/research/darling-l04 /out'
```

The replay checks the revision lock, source witnesses, report and kernel
hashes, repeats each control link, adds just the compat dylib to the same
driver, and checks the private provider on each import. Removing nanosleep
must restore exactly its diagnostic in libsystem_c. Logs remain under
/out/compat-*/. The existing flat libsystem_blocks link stays flat. This
does not test dyld loading, runtime behavior or an integrated guest gate.

## Worker result

On Debian trixie with LLVM 19.1.7 the pinned build produced 67 arm64
images. I02-1 verified both tables. L04-2 alone reproduced gaps.json
SHA-256 `f3370bb05f51101e395d07dfc11e7ca18809635f841d1e7bc80f80d8d031efd1`.
The compat dylib SHA-256 was
`81546f1b243fb87b58b9dc5df5ab3183cef9ef7db86b4f657f4a982bba388381`.
[Replay output](replay.txt) includes all eleven results and both negative
controls. All 38 previously missing references bound to this provider.
No unresolved link remains in this sample. Merge depends on #372.
