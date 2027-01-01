# L05-1 · Darwin arm64 strings

Run `runtime/c-strings/check.sh` from the repository root with Rust 1.90.0
(aarch64-unknown-none-softfloat), LLVM/LLD 21, Python 3 and QEMU 11.1.2.
The check builds temporary C06 images, relinks C04's protected objects
with strings.c and runs a compiled caller through C05 at both slides.
It uses the public F01-1 fixture and compares complete streams and status
against fixtures/native/expected/{fail-open-missing,fail-read-directory}.json.
Those records supply the two error messages. The numeric and string vectors
are in caller.c. The final byte of an aligned 16 KiB page terminates "z".

Only base 10 in the C locale is supported. No digits leaves errno intact
and sets the end pointer to the original input. Overflow sets ERANGE
through C04's __error and scans the remaining digits. strerror returns
immutable static text for ENOENT and EISDIR. Other errors and bases
emit T0 UNSUPPORTED svc_4177 followed by a breakpoint.

Provider mutations exercise signed-byte comparison, length, overflow
reporting, end pointer and stderr. A missing _strcmp must refuse entry.
The harness and test setup derive from runtime/file-io under Apache-2.0.

## Integration handoff

C04 can add strings.o once to build-protected.sh using the compile flags
in guest.py. Keep C04's __error and the existing install name. I04 must
select a single owner for _strcmp, _strlen, _strtol, _strtoul and _strerror
before combining libc providers. The shared build remains unchanged.
Private replay, general L05 and C07 acceptance are outside this check.
