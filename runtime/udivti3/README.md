# L08-1 · Darwin arm64 unsigned division

Run `runtime/udivti3/check.sh` from the root with the C04-3 toolchain.
The original leaf implements unsigned 128-bit quotient only. Callers must
reject a zero divisor. Clang computes the remainder in the caller.

`sh runtime/udivti3/build.sh OUT` stages the protected C04 objects plus
`udivti3.o` under /usr/lib/libSystem.B.dylib. The unextended provider is
retained as without.dylib for the refusal test. For shared integration,
C04 should add this object once to build-protected.sh and retire the local
relink. If L08 supplies the same symbol, select one provider before linking.

## Public evidence on main base 6d65ca8

Linux x86_64, Rust 1.90.0, Clang 21.1.8, QEMU 11.1.2 TCG.
The test builds a freestanding caller from the public C01 parsing, printing
and division functions at -O1 with a protected main. It leaves the frozen
source and build flags untouched. C05 prepares the images and the C04-3
harness records separate EL0 writes and exit status.

- Both C05 layouts resolved the caller GOT slot to executable ___udivti3.
  The object has no calls and neither object nor provider has undefined symbols.
- 11 cases per layout matched Python integer arithmetic and exact stream
  bytes and status. normal-divide-u128 and fail-divide-zero also matched
  the committed C01 outcomes. The latter still returned 66 with a trapping
  helper. Invalid operands returned 65.
- Without the export, startup refused both layouts with unresolved_symbol
  for ___udivti3 before entry. Flipping quotient bit 127 in the helper
  failed grading on both layouts.
- Baseline runtime/libsystem/check.sh and integration/dynamic/check.sh
  passed separately. They still use their existing providers.

No private C01 replay. The next divergence remains unknown pending
independent evaluation after C04 integration.
