# runtime/libpthread (L06)

Tirol-original `libsystem_pthread.dylib` for Darwin arm64: the pthread ABI Mac binaries
compile against, implemented on the K01 kernel interface (`kernel/pthread`). Apache-2.0,
original code; Darwin numbers come from `facts/darwin-pthread.json` (read from APSL
libpthread-539, see `PROVENANCE.json`).

```
./check.sh      # build, inspect, facts, guest at two slides x 100 seeds, negative control
python3 -I tools/run.py --seeds 5            # quick run
python3 -I tools/run.py --mutant mutex-sig   # negative control alone (must FAIL)
```

Needs python3, clang/ld64.lld/ld.lld/llvm-objdump/llvm-nm (LLVM 19 tested), QEMU
(11.1 tested) and rustup toolchain 1.90.0 with target `aarch64-unknown-none-softfloat`.

## Layout

- `include/l06_pthread.h`: public ABI: `pthread_t` (8192 bytes), attr/mutex/cond/once/rwlock
  sizes, static initializers with Darwin signatures, QoS classes, introspection hooks,
  cleanup macros.
- `src/`: the dylib. `sys.c` (svc, ulock, unsupported trap), `sync.c` (os_unfair_lock,
  mutex, once, cond), `pthread.c` (init, create/exit/join/detach, TSD keys, QoS,
  introspection, cancellation).
- `qemu/`: test guest: K01's `Process` plus tirol-traps, an arena VM for mmap/munmap,
  snapshot/restore of writable ranges between seeds, seeded preemption.
- `tests/`: EL0 programs (`prog.c` is also buildable on a Mac), start code, link script.
- `vectors/`: expected output. `facts/`: Darwin numbers. `tools/run.py`: the runner.

## TSD contract

`TPIDRRO_EL0` is nonzero on every thread. The main thread adopts the launch TSD (512 words);
`pthread_create` threads get `pthread_t + 224` via K01's `bsdthread_register` tsd offset.
Slots follow Darwin: 0 = `pthread_t`, 1 = errno (L04's word, untouched), 2 = MIG reply,
3 = thread port, 4 = QoS, keys from 256. `pthread_setspecific` writes the slot directly.
Keys are capped at 256 (slots 256..511) so every key lies inside the 512-word launch TSD.

## Stubs

- No dyld: the test start code calls `__pthread_init` where `libSystem_initializer` would.
- QoS: `pthread_set_qos_class_self_np` updates TSD slot 4 only (K01 has no `bsdthread_ctl`).
- Cancellation is deferred only (asynchronous treated as deferred); no `__pthread_markcancel`,
  so a thread blocked in the kernel is not woken by `pthread_cancel`.
- Unsupported (trap `brk #0x4c06`, guest prints `T0 UNSUPPORTED <launch> <what>`):
  `pthread_kill`, `pthread_sigmask`, `pthread_cond_timedwait(_relative_np)`, `pthread_rwlock_*`,
  `pthread_setname_np`, `pthread_atfork`, workqueue threads, `pthread_exit` on the main thread.
- Scheduling: `pthread_setschedparam` and the attr sched param are recorded and reported back;
  nothing reaches the kernel (K01 has no `thread_policy`). Default priority 31.
- Main thread stack: no launch arguments describe it, so `pthread_get_stackaddr_np` reports
  the page above the sp at `__pthread_init` and the size is the macOS default 8 MiB.
- Thread names are not kept: `pthread_getname_np` returns an empty name.
- 256 keys instead of Darwin's 512.
- The expected vector is derived from the facts, not from a Mac (no Mac in this ticket).
