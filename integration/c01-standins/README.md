# F01-1-2 · Public caller test doubles

Run `integration/c01-standins/check.sh` from the root with the Linux toolchain
in docs/linux.md plus Clang, LLVM and LLD (including ld64.lld). Everything
builds in a temporary directory. For just the arm64 Mach-O dylib use
`integration/c01-standins/build.sh OUT PATH_TO_C04_DYLIB`. Link the caller
against the stand-in before any overlapping provider. Its install name is
`@rpath/libtirol_c01_standin.dylib`. Never deploy it as libSystem.

The check builds a minimal C04 provider without stdio or abort. The stand-in
uses its write and exit traps. Streams are unbuffered, only stdout and stderr
are supported, and formats outside %s %d %u %x %c %% return -1. The normal
F01-1 hash and BADFD formats need length or width modifiers. Use the real
C04-3 for those. Abort writes a marker to stderr and exits 86.

The first QEMU boot reproduces stock A12's RELATIVE_DYLIB_PATH refusal.
A temporary copy of the planner then resolves just this ID to C06's fixed
libc06 slot. The linked bytes retain their original ID and dependency.
pid.c supplies the displaced c06_pid_seen via getpid. This tests neither
general rpath resolution nor libc06 initialization. C06's fourth launch
supplies its malformed libc06 instead, failing on missing symbols before
fixups. The verifier checks both slides, the third launch and cleanup.
F01-1 checks the public error prefix through the last colon. L05-1 checks
the full bytes from fixtures/native/expected. No private captures.

Run `python3 -I integration/c01-standins/lint.py` for strict tree-wide lint.
It fails even on the assignment text in PLAN.md, planning/tasks.json and
first-wave/next/F01-1-2.md at 6b687f62. Until the coordinator removes these
mentions, check.sh uses --baseline to tolerate one exact hashed assignment
line per file. New occurrences still fail. The scratch control uses strict mode.
