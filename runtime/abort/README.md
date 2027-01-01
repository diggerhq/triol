# F06-1 default self-abort

Run `runtime/abort/check.sh` on Linux with rustc, Clang, ld64.lld, llvm-nm,
llvm-objdump and Python with Unicorn 2.1.4. All builds use a temporary directory.

## Coordinator integration

* Compile `abort.S` as arm64-apple-macos14 and include its object in C04's
  protected libSystem link. Keep the legacy ABI fixture unchanged. The check
  relinks the protected objects locally. The unchanged shared build fails
  the public caller link with undefined symbol `_abort`.
* Include `handler.rs` as a module or build `lib.rs` as a freestanding library.
  Give each new single-task launch a fresh `Record::default()`. At C06's
  synchronous EL0 trap, before B02, call
  `record.handle(task.pid(), esr, &frame.x)` with the same PID as getpid.
  PassThrough continues existing dispatch. Reject WrongTarget, UnsupportedSignal
  and UnsupportedMode without changing task state (e.g. ESRCH, EINVAL and
  EINVAL with carry set). AlreadyTerminated is a kernel lifecycle error.
* Terminate must never restore the caller. Carry the recorded signal through a
  distinct terminal outcome, report signal 6 with null exit, then run common
  task teardown. A07 v0 lacks this outcome. Do not encode it as exit 134 or a
  fault. Check frame and descriptor deltas and launch a healthy task afterward.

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

This is component evidence only. The missing-export control is a static link
failure. Guest loader refusal, kernel termination, cleanup, relaunch,
independent grading and frozen replay remain unverified. No next private
divergence is inferred from the public import inventory.
