L10 claimed by cs_rffj1kp6kf8mze25 on worker/L10 at 9f593cc for Mohamed Habib.

# L10 · single-threaded CLI logging

Run `runtime/oslog/check.sh` from the repository. Local result on Linux x86-64
with Clang, LLD and LLVM tools 21.1.8, Python 3 and cc (2027-01-01):

    PASS host controls, stderr vector and arm64 Mach-O link

* Host pass. Clang's builtins encode the arguments. All five levels in
  `probe.c` match `expected.txt` byte for byte. This is an original synthetic
  vector. SHA-256 of probe.c is
  `cf9f3a09498077f89951d6d69e49ceec09cbb1da7e38dab3eb9da6bef6164780`.
* Negative control pass. Change offset 8 of the mixed test buffer from
  0x21 to 0x22 (private string becomes public). Expected and observed
  MALFORMED, zero output, no read of address 1. Also checks all truncated
  lengths, excess bytes, summary bits, count, width and unsupported formats.
* Host callback pass. Nested activities restore the outer label, signpost
  begin/end retain the ID, event text stays on one line and sink failure
  returns IO_ERROR. The void ABI drops malformed or oversized records.
* Cross-link pass. The script builds L04 in temporary storage, links
  arm64 libsystem_trace against it (only import `_write`), checks the L04
  unsupported breakpoint and links the probe against trace. No SDK needed.
* **Blocked** on an authorized reference Mac and integrated guest loader/run.
  On the reference profile build `clang -arch arm64 probe.c -o l10-probe`,
  record build, logging policy, toolchain and binary hash, run once and collect
  `log show --last 1m --info --debug --style json --predicate 'subsystem == "dev.tirol.l10"'`.
  Isolate that process and time window. Grade the unchanged executable in
  Tirol against each captured message and level. Missing levels remain
  unverified. No guest T0 transcript or native parity claim.

## Boundary

The in-process caller supplies stable NUL-terminated strings, readable payload
bytes and valid public string pointers. Never deserialize pointers from IPC.
The two-byte summary and argument count precede packed descriptor, width
and little-endian value tuples. Validate everything before rendering.
Support %% and d/i/u/x/X (32-bit or l/ll/z), s, {public} and {private}.
Unmarked strings and all private values are redacted. No width, precision,
floating point or Objective-C formatting. Unsupported formats in the ABI,
activity flags, os_activity_apply and os_log_with_type trap. Symbols outside
the implemented subset remain unresolved. No object retain/release or TLS.
Repeated subsystem/category pairs share a handle, even at capacity.
There are 64 distinct process-lifetime handles and 64 activities, 127-byte labels,
1023-byte formats, 2552-byte buffers and 1024-byte records including newline.
Use distinct caller-owned scopes in LIFO order. Only the active name is sent.

CLI writes fd 2. Y06 can install a synchronous callback with
`tirol_set_logd` (zero on success, copy before return, NULL restores CLI).
Y06 transport and persistence are absent at this base. Proposed record:

    v=0|level|subsystem|category|activity|message
    v=0|event-or-begin-or-end|subsystem|category|activity|id|name|message

Split only the fixed prefix. Labels reject pipes and ASCII controls.
Message CR/LF become spaces. Both sinks receive the same redacted bytes.

Original generated C, shell, tests and vectors under repository Apache-2.0.
Interface references are the L10 brief, L04 build/trap convention, public
Apple Developer OSLog, os_signpost and os_activity API descriptions and
local Clang 21.1.8 builtin observations. ABI assumptions are provisional.
No third-party source, notices, SDK files or binaries imported.
