# F06-1 default self-abort

Run `runtime/abort/check.sh` on Linux with rustc, Clang, ld64.lld, llvm-nm,
llvm-objdump and Python with Unicorn 2.1.4. All builds use a temporary directory.

## Shared integration

C04 links the abort object into protected libSystem. The local negative
control omits that object. The shared C06 kernel keeps a fresh signal
record per task. A07's Exit transition unwinds the EL0 runner only.
The kernel takes the termination reason from the signal record or B02
exit status, which must be mutually exclusive. Invalid targets get ESRCH
and invalid signals or modes get EINVAL with carry set.

## Interface evidence and limits

A02 and B02 specify the SVC convention and getpid. L04's
`runtime/libsystem_kernel/facts/xnu-l04.json` (xnu-12377.121.6, BSD 37)
records kill(int pid, int signum, int posix). This subset chooses 1 for
POSIX mode. The table marks kill no_stub, so this does not assert a Darwin
libc implementation sequence. `spec/dynamic/vectors/samples.json` supplies
SIGABRT 6. Only positive self PID, default disposition and one task are in scope.

The local check uses the two non-overlapping slides from integration/native
(adjusted A and B). It binds the compiled caller's sole GOT import using the
provider export trie, runs ARM64 instructions, supplies getpid and sends the
observed kill registers to the Rust handler on the host. Unexpected syscalls
fail, including any write. The instruction budget detects loops. Separate
runs inject exit 134, ordinary return, getpid failure and resume after kill.
The last two must reach BRK. Rust tests also cover refusal and record lifetime.

The independent [C06 guest check](../../integration/dynamic/tools/abort.py)
compares both layouts with the public signal reference. It checks the
slid kill site, empty streams, no ordinary exit, release of task resources
and a healthy successor. It also checks guest loader refusal without the
export. See the [private replay procedure](../../integration/native/README.md)
for the next C07 blocker.
