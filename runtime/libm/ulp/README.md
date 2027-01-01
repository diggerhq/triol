# L12-1 · Darwin libm accuracy

Linux host measurement of the arm64 Mach-O library built by L12. The export
inventory is ../facts/exports.json. The parent component and its MPFR vectors
remain read-only. See the [brief](../../../first-wave/next/L12-1.md).

Run `runtime/libm/ulp/check.sh` from the repository root on Linux with
clang, lld, llvm, qemu-system-aarch64 and python3-gmpy2. Set L12_PY to
a Python executable if needed. Allow about 2 GiB of temporary disk space.
The verifier regenerates the vectors, builds twice, checks the export trie,
runs the actual dylib in L12's QEMU harness and compares the complete CSV.
The final **expected** grade failure must be specific to sin. A temporary
build uses the existing sin rename hook with our own mutant.c, moving results
up four steps only on [0.5, 0.75). The verifier requires an over-limit
maximum with its input in that interval and no unrelated failures.

## Reading table.csv

One v0 row per Mach-O export, stripping the leading ABI underscore.

* 212 numeric names cover 149 implementations. Darwin arm64 long double is
  binary64. L12 checks that each exported alias shares its target address,
  so aliases share the target's vector and measurement (source column).
  The two __exp10 names are invoked directly.
* 15 directed entries cover environment operations, error handling and NaN
  constructors, including nanl via nan. Two objects are data. The 66 complex
  entries are unsupported trap stubs verified by inspection. Blank maxima
  mean no ULP result exists.
* Each vector has 101728 records. L12's oracle starts with up to 1728 edge
  tuples including signed zeros, subnormals, infinities, NaNs and large
  arguments, then samples using the SHA256 of the source name as seed.
  The verifier prints SHA256 of the concatenated little-endian vectors in
  sorted source order. The longer vectors have their own CSV expectations.
  L12's 100000-record pins are untouched.
* max_ulp is distance in representable steps from MPFR rounded to the
  result format or L12's exact IEEE/C rule. Both stret components count
  toward the maximum. Integers must match exactly. Sign-of-zero, NaN and
  auxiliary mismatches fail separately. skip counts unspecified primary
  results excluded by the L12 oracle.
* For positive maxima, index is the first worst record (zero based).
  a,b,c are raw hexadecimal input words from the record. Float uses the
  low 32 bits. Unused words are zero. Integer arguments occupy c in two's
  complement, so jnf's worst case is order 16 and float bits 0x423adcfc.

## Proposed children

L12_limit is the measured baseline from ../facts/ulp.json. All rows meet
it. The brief gives a 1 ULP core target without a membership list or
per-symbol Apple limits. Apply that screen conservatively to every numeric
row. The proposal column files one candidate per exceedance with its worst
input (31 names, 25 implementations). Ask the runtime/libm owner to check
each against the applicable bound and correct confirmed errors in the
shared implementation. Mac validation depends on I03/A09. The table makes
no claim of measured Darwin accuracy or a global error bound.

Original Apache-2.0 test code. CSV generated locally from the merged L12
build, tools/oracle.py (gmpy2/MPFR), harness/driver.c and facts. No new
vendored source or runtime dependency.
