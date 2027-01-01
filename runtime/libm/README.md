# runtime/libm: Darwin libsystem_m from musl (L12)

An arm64 Mach-O dylib, `/usr/lib/system/libsystem_m.dylib`, built from musl v1.2.5's math
sources (MIT, imported through I01 into `third_party/musl/`, untouched) plus original Darwin
glue in `src/`. It has no dependencies: Darwin's libm reports errors through floating-point
exceptions (`math_errhandling == MATH_ERREXCEPT`), so it never sets errno and needs nothing
from libsystem_kernel (L04).

```sh
runtime/libm/check.sh                              # everything; exit 0 = pass (~1 min, 16 cores)
python3 -I tools/run.py --out build                # build, inspect, 10^5-input vectors, guest, grade, pins
python3 -I tools/mutants.py --out build/mutants    # 3 planted rounding bugs, each must fail
python3 -I tools/run.py --only sin,expf            # a subset (pins compared on it)
python3 -I tools/run.py --write-vectors            # re-pin vectors/v0.json and facts/ulp.json (review the diff)
```

Needs python3 with gmpy2 (`apt install python3-gmpy2`; MPFR is the oracle), clang, ld64.lld,
ld.lld, llvm-objdump, llvm-nm (LLVM 19.1.7 tested) and qemu-system-aarch64. `L12_PY`
overrides the interpreter `check.sh` uses. Build output and vectors go to `build/`, never
committed.

## What is built

| Part | Count | Source |
|---|---|---|
| Exports | 295 (`facts/exports.json`) | |
| Implemented | 229 | musl `src/math` (+ aarch64 asm), `src/darwin.c`, `src/fenv.c` |
| of which aliases | 66: 64 `l` names, `__exp10`, `__exp10f` | ld64 `-alias` (long double is binary64 on Darwin arm64); `__exp10*` alias musl's internal `exp10*` |
| Unsupported | 66 complex functions | `movz x16,#index; brk #0x4c12; ret`, reported as T0 UNSUPPORTED |

`src/darwin.c` adds what musl lacks or does differently: `__sinpi`/`__cospi`/`__tanpi` (and
`f`), `__sincos_stret`/`__sincospi_stret` (and `f`), Darwin `FP_*` values in
`__fpclassify*`, `__math_errhandling`, and an `acosh` wrapper (musl 1.2.5 returns a finite
value for most x < -1; Darwin and C want NaN + invalid). `src/fenv.c` uses Darwin's
`fenv_t` = {fpsr, fpcr} and `FE_*` values.

## Tests

`tools/run.py`:

- **Build** twice, byte-identical.
- **Inspect.** arm64 dylib, install name, no load commands for other libraries, no
  undefined symbols, no rebases or binds, exports exactly `facts/exports.json`, every alias
  at its target's address, every unsupported entry the 3-word trap with its index.
- **Vectors.** `tools/oracle.py` draws 10^5 inputs per function for 149 functions
  (specials first, then uniform, exponent-window and raw-bit inputs; seeded by name) and
  computes the correctly rounded result with MPFR. Vector sha256s are pinned.
- **Guest.** QEMU virt runs the library bytes at EL0 at two load slides across 16 batches
  (a small EL1 kernel, C04's boot.S, an integer-only driver and an FP call trampoline).
  Per function it prints an ULP histogram, the worst input and an FNV hash of every output.
  Directed checks cover rounding modes, exception flags, the fenv calls, `signgam`, `nan`,
  `__math_errhandling` and that unsupported entries trap with the right index.
- **Grade.** No NaN, integer, zero-sign or second-output mismatch; max ULP within
  `facts/ulp.json`. 124 of 149 functions are within 1 ULP; the large bounds are musl's
  known weak spots near zeros (`jn`/`yn`/`j0`-`y1`, `lgamma`) and `tgamma` (8).
- **Pinned.** Per-function result lines (histogram + output hash) and the directed
  transcript equal `vectors/v0.json`, so any change in any output is flagged.

`tools/mutants.py` (negative controls): `cbrt_up_all` (every result +1 ULP) must fail the
ULP bound; `sin_up_sparse` and `expf_down_sparse` (about 1 in 1024 results off by one ULP,
inside the bound) must fail the pinned result line.

## Limits

- The reference is MPFR, not a Mac: the Mac-built vector and reference profile wait on
  I03/A09. When they land, `facts/ulp.json` becomes the Mac-vs-guest bound.
- The export list and fenv layout are from public interface knowledge, not read from a Mac.
- Unspecified cases are not graded: `fmax(-0, +0)` sign, signaling NaN inputs, and the
  zero sign of `jn`/`yn` at infinity.
