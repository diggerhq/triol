# L05-1-1 host differential

Run from the repository root on LP64 Linux with glibc, Python 3.10+ and Clang.

```sh
python3 -B qa/c01-chain/c-strings/check.py --decimal-only
python3 -B qa/c01-chain/c-strings/check.py
```

Both commands exercise every base. The first permits an entirely unsupported
nondecimal base per function for the L05-1 decimal profile. Partial support,
wrong values, unexpected decimal traps and surviving mutants fail. The second
requires full support and currently exits 1. For example, with errno 42,
`strtol("0", &end, 0)` should return zero and advance one byte with errno
unchanged. L05-1 explicitly traps. Keep full acceptance on hold.

The model uses byte ordering (only strcmp sign is specified), byte lengths,
C whitespace, pre-C23 prefix rules and arbitrary-precision arithmetic before
LP64 range checks. Each vectors.json example gives ASCII input, base,
unsigned flag and expected [value, byte offset, errno]. The digest covers
compact JSON [v, seed, bases, rows] with each row [name, left hex, right hex].
42 named cases precede 10,000 seeded pairs. Linux libc checks the model
separately. It never supplies provider results or Darwin reference evidence.

The runner reads the checked-out runtime/c-strings/strings.c, prints its
hash and builds temporary copies with renamed symbols and builtins off.
Only the arm64 unsupported instruction sequence becomes a host longjmp.
A single-threaded variable stands in for C04 errno. The boundary pair ends
at the last readable byte before two respective PROT_NONE host pages.
Signed comparison and shifted end pointer mutations apply to separate builds.
No guest execution, SDK, private C01 artifacts or Mac observations are involved.
Original Apache-2.0 code based on the ticket, L05-1 interface and public
C string and conversion semantics.
