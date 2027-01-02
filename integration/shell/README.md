# I05 interactive shell

Claimed by worker/I05 for [the I05 brief](../../first-wave/next/I05.md).
The brief reserves edits to this subtree. The PR carries the worker return.
Speculative QEMU test only. No Mac comparison or shell gate claim.

Run `integration/shell/check.sh` from the root with the repository Rust toolchain,
Python 3.10+ and qemu-system-aarch64 supporting virt-8.2. To record, run
`cd integration/shell && ./check.sh evidence/probe.cast`. The [cast](evidence/probe.cast)
groups output at prompt boundaries using host elapsed seconds. Replay slowly
(`asciinema play -s 0.001 evidence/probe.cast`). [Run log](evidence/run.txt).

All three boots use a standalone bare-metal test ELF on one QEMU TCG CPU.
The Python driver sends [input](session.json) over PL011 and compares terminal
bytes including CRLF, echo and the EOF backspaces. The expected bytes are
handwritten test expectations. The private end marker follows descriptor
cleanup and is excluded from the terminal comparison. The host stops QEMU.
This is neither the integrated Tirol boot nor a T0 success stream.

* F01 creates the directory and files, F07 handles open/write/read/close
  and a 64-byte pipe. The writer closes before the reader starts. The 19 bytes
  fit without scheduling. Reads of 14 then 5 split the literal `buffer`.
  The second build discards the final nonempty pipe read before matching.
  Only the loss of the complete matching output line is an expected rejection.
* K14 handles canonical input, echo, job groups and foreground ioctls.
  The child restores default stop dispositions. Its background read must
  request SIGTTIN for the child group and return Restart. After fg the
  child reads and writes a line, sees Ctrl-D and hands back the terminal.
* The third boot sends `/bin/bash` alone. The dispatcher emits
  `T0 UNSUPPORTED 1 shell_exec`. This isolates the missing launch boundary,
  without claiming a trap was observed in an integrated kernel.

### Stubs and handoff

Everything executable in the guest is under tests/. A bounded command
dispatcher replaces Bash and utilities. It supports only the vector grammar,
creation-order listing, literal matching and single-digit status. Output
redirection writes the selected fd directly. K14 process records, signal
capture and synchronous control flow stand in for K11 spawn, K03 stop/continue,
wait and scheduling. The prompt and stopped-job message are synthetic.
No EL0, Mach-O loader, real shell, native reference or imported code is present.

I05-1 should stage an I01-reviewed I02 userland with notices and wire a
controlling terminal to actual EL0 processes after K11/K03. I05-2 needs an
authorized reference capture with identical binaries, cwd, environment,
terminal settings and inputs. Freeze prompt and job notification policy
before comparing. Keep the synthetic oracle separate.
