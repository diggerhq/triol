# Foundation core • N02

Speculative manual-reference-counted subset. Include Foundation.h for SDK-free
Objective-C clients. Compile Strings.m, Collections.m, Values.m and Darwin.m
for the target. Never link tests/Host.m into a guest. No external sources
imported. See NOTICE and PROVENANCE.json.

## Reproduce on Linux

Install clang, libobjc4 and python3 on Debian trixie. Run from this directory.

```sh
./check.sh
SANITIZE=1 ./check.sh  # optional, requires compiler-rt
```

The script compiles five arm64 Mach-O objects without an SDK, then separately
builds and executes the same class implementations on GNU libobjc. Compare
stdout, stderr and status with tests/cases.json. The positive probe covers
each family. The two TestKey cases differ only in the second key's hash.
Removing the hash comparison makes the bad case exit 0 and fails the suite.
The cf case invokes R03-facing methods directly. Exit 78 checks the reason
passed to a host stand-in. Only a kernel serial record can prove T0 UNSUPPORTED.

## Scope

E04 ranks classes and selectors separately (research/v2-demand/ranked/N02.tsv
and selectors.tsv). NSError, NSString and NSNumber lead class demand. The
probe prioritizes init, respondsToSelector:, isEqual:, class, isKindOfClass:,
count and hash, then length, boolValue, integerValue and userInfo. NSObject
and message dispatch belong to R01. Test-only code supplies a root class,
retain counts, one bounded autorelease pool and a surrogate description key.
The test harness checks for live objects at normal exit. It is single-threaded.

* Strings accept NUL-terminated UTF-8, reject malformed scalars, index UTF-16
  code units and compare literally. Borrowed views expire on mutation or
  deallocation. The R03 selectors cover ASCII and UTF-8 copying and UTF-16
  views. Encoding hints choose ASCII or UTF-16 only. CF object registration,
  constant dispatch and cross-runtime hash compatibility remain unverified.
* Small collections use linear scans. Arrays and sets retain members. Maps
  copy keys and retain values. Mutable operations require external exclusion.
  No cyclic equality, reentrant mutation or concurrent access support.
  Each allocation is capped at 2 GiB minus one byte. Callers supply readable
  input buffers of the declared lengths and writable outputs.
* Values cover signed integers, pointers, copied data, explicit reference
  times, explicit error descriptions, exception metadata, one index range,
  BMP membership and UUID bytes. No class clusters or general formatting.
  See Foundation.h for the exact surface. Explicit unsupported paths (clock,
  random UUID, localization fallback, raising, unsupported encoding, invalid
  ranges or allocation failure) use the R01 BSD 521 convention. Unlisted
  selectors need runtime forwarding and are outside this subset.

## Integration blocker

At base 2625696 both commands fail with missing paths (128).

```sh
git cat-file -e 2625696:runtime/objc
git cat-file -e 2625696:frameworks/CoreFoundation
```

Even a client evaluating [NSString stringWithUTF8String:"x"] needs the
NSObject superclass and Objective-C dispatch. Darwin.m additionally requires
the CF constant-string class. Hold for R01 #255, R03 #253 and N01 #231.
The N01 Darling port must select one provider per class to avoid duplicates.

For a future approved reference capture, build tests/probe.m with
`clang -DREFERENCE -fno-objc-arc -framework Foundation tests/probe.m -o probe`
on the pinned Mac. Capture the binary hash, stdout, stderr and status and
grade those same bytes in the guest. This has not run. The Linux vector
is synthetic and must never replace the reference.
