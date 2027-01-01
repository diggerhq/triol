# F01-1 · Read-only guest files

Run `runtime/file-io/check.sh` with Rust 1.90.0 (aarch64-unknown-none-softfloat),
Clang/LLD and LLVM tools (tested with 21.1.8), Python 3 and
qemu-system-aarch64 (tested with 11.1.2). The check builds in a temporary
directory. It boots the shared C06 kernel with the file-fixture diagnostic
feature and the protected C04 library. Only that feature seeds data.bin
from the public case vector. The ordinary kernel starts with an empty VFS.

## Integration

* The protected libSystem links file.S once. It supplies the L04 names
  _read, _close and ___open, plus variadic _open. Exclude duplicate L04
  stubs and use C04's ___error for both initial and thread-local errno.
  BSD selectors 3, 5 and 6 follow runtime/libsystem_kernel/facts/xnu-l04.json.
  Apple arm64 passes unnamed mode on the stack when O_CREAT is set
  (F01 bit 9). Only zero flags are served. Other flags produce an
  observable B02 unsupported outcome and ENOSYS.
* Keep Vfs in static storage outside the kernel stack. Give one running
  task exclusive access via Files. Seed only trusted public bytes before
  entry. Drop Files after run_user on every terminal path. The fixture
  nodes persist in Vfs, while open descriptions and cwd references do not.
* Call Files::handle before B02 on EL0 SVC. Forward None to B02 and
  propagate all other outcomes including Unsupported. F01 owns descriptor
  allocation. B02 serves writes only to surviving console slots. Stdin
  defaults to empty. No guest file writes, host paths or concurrent tasks.
  Reads return at most 4096 bytes and commit the offset after checked
  A06 copyout. Paths use checked copyin through the first NUL.

## Per-launch stdin

The diagnostic `stdin-fixture` feature embeds a public input from the fixture
directory. Each new task gets its own unread slice. The kernel records the
live descriptor's backing bytes before guest entry only in this test build.
An invalid destination leaves the offset unchanged. Closing fd 0 removes
access to the slice, so a file opened on the reused descriptor reads VFS data.

The ignored-input test requires the C01 newline and the eight input bytes
from `cases.json`. Dropping the input or changing one byte must fail the
delivery check even when the output still matches. A separate caller reads
three then five bytes on both slides and checks repeated EOF, EFAULT,
close and reuse. The public reader verifies the transport independently
of the frozen executable.

## Public evidence

guest.py consumes fixtures/native/cases.json and the four corresponding
expected JSON records. The public data.bin SHA-256 is
`f3a25aa93aa2fbba28d79260535bbd6a5eb0fc1c24a8b0f04e12b484c1dfe363`.

Both C06 slides matched the full 768-byte payload and FNV-1a 6217cec5 after 17 and 751
byte reads, then EOF. Errors matched ENOENT and EISDIR through the colon
before L05 error text, both status 2. After close(9) and clearing errno,
write(9) produced `write -1 errno 9 EBADF` plus LF and status 4.
The caller checks EFAULT, descriptor reuse and console replacement.
Exit, SIGABRT and breakpoint runs leave zero open files and a healthy
third launch. A one-byte mutation changed the hash to 6117cd32.
False success and wrong errno failed the closed-read assertion. Removing
_close refused the same executable before entry at both slides.

This is a compiled public caller. Frozen C01 replay and the next private
divergence are outside this run. No C07 or gate claim.
