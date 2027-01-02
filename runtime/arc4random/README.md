# K10-1 · arc4random on ChaCha20

`arc4random`, `arc4random_buf` and `arc4random_uniform` for the C02 jq profile
(`svc.entropy`), in original C (`arc4random.c`). Run from the repository root:

```sh
runtime/arc4random/check.sh   # ref.py self-test, host checks, C06 guest checks under QEMU
```

Needs what `runtime/c-strings/check.sh` needs (Rust 1.90.0 with
aarch64-unknown-none-softfloat, clang and ld64.lld 19+, QEMU 10+, Python 3) plus a host `cc`.

## Design

- The keystream is the RFC 8439 ChaCha20 block function. `getentropy(48)` fills state
  words 4 to 15: key, 32-bit block counter and nonce.
- Each refill makes 16 blocks (1024 bytes). The last 48 bytes become the next key and are never
  handed out (fast key erasure); callers get the first 976. Handed-out bytes are wiped from the buffer.
- Every 1600 refills (1,561,600 bytes) the next refill reseeds from `getentropy` first.
- Every call compares `getpid()` with the pid at the last seed. A change (fork) reseeds and drops the buffer.
- `arc4random_uniform(n)` redraws values below `2^32 mod n`, then returns `r % n`. n < 2 gives 0.
- If `getentropy` fails, the provider calls `abort()`. It never returns predictable bytes.

No lock: the C06 guest has one thread. A pid can repeat after two forks. See Unknowns.

## Checks

`ref.py` is an independent Python model of the design above plus the stub's test seed.
It self-checks against the full RFC 8439 2.3.2 block.

Host (`host.sh`, with the host's getentropy, getpid and fork):

| Check | Passes when |
|---|---|
| `chi` | chi-square of 600,000 draws below the 0.999 quantile, for n = 10 (10 bins) and n = 3·2^30 (3 bins) |
| `fork` | parent and child draw different 32 bytes after a fork |
| `vector` | with a fixed getentropy, the first 16 bytes are RFC 8439 2.3.2 |
| mutant `modulo` (`r % n`) | must fail `chi` |
| mutant `no-fork` (no pid check) | must fail `fork` |

Guest (`guest.py`, C06 at two slides). libSystem is C04's protected objects plus
`stubs/getentropy.S` and `arc4random.o`, in a temporary build only.

| Run | Expected |
|---|---|
| `seeded`, -cpu max, test seed | stdout starts `10f1e7e4…71c4` (RFC 8439 2.3.2) and matches `ref.py` in all five segments: `rfc8439_block0`, `arc4random_words`, `uniform_rejection`, `uniform_10`, `rekey_after_reseed` |
| `rndr`, -cpu max, RNDR | both launches exit 0 with different, non-RFC bytes |
| `absent`, source reported missing | `T0 UNSUPPORTED n entropy_source`, then `T0 SIGNAL n 6` (abort), no bytes |
| `a76`, -cpu cortex-a76 | `T0 UNSUPPORTED n entropy_source`, no bytes from any launch |
| mutant `never-rekey` | first failing segment is `rekey_after_reseed` |
| mutant `modulo` | first failing segment is `uniform_rejection` |
| mutant `absent-export` | launch refused: `_arc4random in /usr/lib/libSystem.B.dylib`, `UNRESOLVED_SYMBOL` |

On cortex-a76, C04-2's guard seeding refuses the launch before `main`. That
happens before arc4random runs, so the `absent` run exercises the call's own
unsupported path on a CPU that has FEAT_RNG.

## Stubs

- `stubs/c06_entropy.py` builds a temporary copy of the C06 kernel that serves BSD 500 through
  K10's `tirol_commpage::entropy::getentropy`. C06 does not route 500 to K10 yet.
  - Feature `k10-1-test-seed` is the test seed K10 does not have yet. The first six words are the
    RFC 8439 2.3.2 key, counter and nonce; then splitmix64(index). It restarts at each launch.
  - Feature `k10-1-absent` reports no source.
- `stubs/getentropy.S` stands in for L04's generated `_getentropy`. C04's protected libSystem does not export it.

## Integration (C04 owner)

- Link `arc4random.o` once into the protected libSystem (exports `_arc4random`, `_arc4random_buf`,
  `_arc4random_uniform`). It imports `_getentropy`, `_getpid` and `_abort`.
- `_getentropy` must come from L04 or C04, replacing `stubs/getentropy.S`.
- C06 needs a BSD 500 branch calling K10's `getentropy` with RNDR (see the stub). K10 needs a
  test-seed `Source` if the RFC vector is to run against the real kernel.

## Unknowns

- Thread safety: add a lock (os_unfair_lock or libpthread) once guest threads exist.
- pid reuse: reseed detection misses a grandchild that gets the original pid. Darwin uses
  an atfork hook, and that is not available here.
- The real Darwin output is not compared: arc4random output is random by contract.
