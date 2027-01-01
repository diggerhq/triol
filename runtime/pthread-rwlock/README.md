# L06-4 • pthread read-write locks and thread names

Claimed on worker/L06-4 against main's K01 and read-only L06
af357169d3d8585817ec390da8c3783804ee28ca. Integration belongs to L06.

Run `runtime/pthread-rwlock/check.sh` from the repository root on Linux with
Git, Python 3.10+, LLVM 19 (including clang and both lld drivers on PATH),
QEMU system AArch64 and rustup 1.90.0 with aarch64-unknown-none-softfloat.
Pass `2` for a smoke run. The first output line locates the temporary tree
containing check.log, result JSON, ELF files and per-slide serial transcripts.
A shallow checkout needs network access to fetch the exact L06 commit.

The script extracts only runtime/libpthread and links the current kernel
directory into the scratch tree. check.py imports the pinned runner, supplying
a test build callback, a separate expected export set (the original plus four
attribute functions) and a new program alongside both original vectors.
threads.c includes L06's pthread.c with nine displaced definitions renamed
and hidden at link time. This gives the name functions access to the private
thread registry without changing L06. Keep its lock across lookup and copy
so a detached thread cannot unmap its storage during a read. Names occupy
64 bytes of zero-initialized padding before TSD, including the NUL. A longer
name returns ERANGE. Short output buffers receive a terminated prefix.

## Lock protocol and limits

The 200-byte object keeps the Darwin signature at byte zero. First use
atomically promotes the static signature without touching the initially
zero state at byte eight. The state is zero when free, odd for the owning
writer's port or twice the number of readers. Acquire and release operations
synchronize access to protected data. Only a transition to zero can make
a blocked request eligible. Wake all then, since readers and writers wait
on the same word and compete again after waking.

This differs from Darwin's psynch_rw_* protocol. All blocking uses K01's
untimed ulock_wait and ulock_wake via L06. Readers can enter while a writer
waits, so sustained traffic may starve a writer. Read ownership is counted
in aggregate. Callers must not destroy a lock with outstanding users.
Attributes round-trip both sharing modes. K01 lacks shared ulocks, so
initializing a process-shared lock returns ENOTSUP. Names stay in pthread_t
and do not reach the kernel.

## Sources and scope

Original Apache-2.0 code and synthetic vector. L06 supplies the header,
facts/darwin-pthread.json, private layout, syscall wrappers, and seeded
single-vCPU test harness. Additional numeric facts (attribute storage,
sharing modes, live signatures, name capacity) come from Apple
[libpthread-539](https://github.com/apple-oss-distributions/libpthread/tree/42d026df5b07825070f60134b980a1ec2552dfee)
include/sys/_pthread/_pthread_types.h, include/pthread/pthread.h and
src/types_internal.h (APSL-2.0, interface facts only). No SDK or Mac run.
