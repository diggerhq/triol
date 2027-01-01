# S01 · CommonCrypto on BoringSSL

Run `frameworks/crypto/check.sh` on Linux with git, CA certificates, Python 3.10+,
GCC/G++, CMake, Ninja and Clang. The check needs network access to the pinned
upstreams. It creates a fresh temporary directory and removes it on exit.
Set JOBS to limit CMake parallelism (default 4).

I01 imports the eight public headers from Apple CommonCrypto-600035 and
the APSL-2.0 text, plus BoringSSL at 5428f81 (Apache-2.0). The two JSON
specs lock both git commits and post-filter tree digests. Each generated
third_party directory contains PROVENANCE.json, SPDX.json, NOTICE and
license text. Keep these with the corresponding sources for image assembly.
No Apple implementation, SDK, corecrypto, binary fixture or upstream source
is checked in. The host builds both crypto and ssl. Only libcrypto is needed
by the adapter. S01 does not expose a TLS service.

## Interface

* One-shot and incremental MD4, MD5, SHA-1, SHA-224/256/384/512. The shorter
  Apple SHA-256 storage omits derived fields. Restore them on aligned locals.
* HMAC for the six public choices. Streaming uses RFC 2104 with inline EVP
  digest bytes and an outer pad so copying the caller's context is safe.
  Recheck layouts, pointer ownership and size assertions on any upstream bump.
* PBKDF2 with all five SHA PRFs. Random uses RAND_bytes with the platform
  entropy provider. No fallback. Freshness checks are smoke tests only.
* CCCrypt and create/update/final/reset/length/release for AES (128/192/256),
  DES and 3DES in CBC or ECB, with optional PKCS#7, plus AES CTR big endian.
  CBC defaults to a zero IV. Legacy algorithms are for compatibility only.
  Release each created cryptor once. Use each mutable context serially.
  Provide valid buffers of the specified size, including an IV of one block
  when supplied. Input and output can coincide or be disjoint. Ignore output
  on any failure. Void functions assume valid arguments.
* MD2, calibration, caller-owned cryptors and symmetric key wrap trap.
  Unavailable cipher algorithms and modes trap too. On Darwin arm64 the
  runtime convention is svc #0x1051 (expected T0 UNSUPPORTED launch svc_4177),
  with a breakpoint if resumed. The Linux test checks SIGILL.

## Evidence boundary

tests/probe.c writes 148 raw bytes in tests/vectors.json order. Cases use
SHA-256 of abc, RFC 4231 case 1, RFC 6070 (two iterations), SP 800-38A
F.2.1 and F.5.1 (first two blocks). The control changes default CBC to
ECB in a scratch copy. Only the CBC result must differ. Other host tests
compare chunking to BoringSSL and exercise retries, in-place decryption,
invalid padding, key size, alignment and RNG calls.

The arm64 compile uses tests/libc declarations and availability macros only.
It proves compilation and instruction selection. No guest provider was linked.
With b pointing at the I01 BoringSSL tree, reproduce the missing target
sysroot from this directory using Bash:

```sh
opts=(--target=arm64-apple-macos14 -ffreestanding -nostdinc -isystem
      "$(clang -print-resource-dir)/include" -Itests/libc -I"$b/include" -std=c++17)
clang++ "${opts[@]}" -fsyntax-only "$b/crypto/sha/sha256.cc"
clang++ "${opts[@]}" -DBORINGSSL_NO_CXX -fsyntax-only "$b/crypto/fipsmodule/bcm.cc"
```

The first fails at C++ memory (L08). Disabling C++ wrappers still needs
stdio.h (L05). Integration also needs allocator, threading, entropy and
libSystem export wiring. No host library may satisfy a guest call.

For an authorized reference owner, build tests/probe.c natively with
`xcrun clang -arch arm64 -O1 tests/probe.c -o probe` on the reference Mac.
Capture the executable hash, profile, stdout bytes, stderr and exit via A09.
Independently replay the identical executable on Tirol at both slides and
compare all three outputs exactly. Exercise a separate unsupported call and
grade its kernel record. The public vectors cannot substitute for this capture.
