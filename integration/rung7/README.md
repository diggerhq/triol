# Rung 7 draft

Claimed [N02-1](../../first-wave/next/N02-1.md) on `worker/N02-1`.
**Blocked for real Foundation.** This is an ungraded guest harness test.

From the root with the C06 toolchain (Linux x86_64, Rust 1.90.0 with
aarch64-unknown-none-softfloat, clang/LLVM/lld 21.1.8, Python 3, QEMU 11.1.2):

```sh
python3 -Bm integration.rung7.capture integration/rung7/evidence
integration/rung7/check.sh
# Repeat using N02's open header as in the saved recording
pin=10f5a17ee8580c011f7aea76f021e387d3705cf7
git fetch origin "$pin"
d=$(mktemp -d)
git archive "$pin" frameworks/Foundation/core | tar -x -C "$d"
N02_INCLUDE="$d/frameworks/Foundation/core" integration/rung7/check.sh
(cd "$d/frameworks/Foundation/core" &&
 clang -target arm64-apple-macos13 -ffreestanding -c Strings.m Collections.m Values.m Darwin.m &&
 llvm-nm -gU *.o | grep -E '(_NSLog|CLASS_\$_NSArray)$')
```

The first command replays the saved E07 bundle offline. The script also
builds a thin Mach-O with chained fixups and an llvm-nm-derived Foundation
TBD, stages one launch in a temporary C06 kernel copy and prints the
artifact directory. The C06 argv nonce returns on fd 1. The cast retains
T0 hex. Decode fd 2 to see the log. The wire oracle fixes the test clock
and one write. The separate byte comparison allows differences only in
the timestamp, pid and tid. The program name, message and LF must match.
Expected text comes from the brief pending I06.

On base 652ae8e0, both headers yielded SHA-256
`d17e0e8bbdf60fb507983b61fae460a3075bd21588faeddd1fad21f3b5d8b7f2`
for c06prog. Ticket r7-d9ae8fad emitted Hello, Tirol and exit 0 with
CLEAN 0 0. Reusing it for r7-cc977510 failed stale_challenge. Changed
message, process, extra bytes and missing newline fail comparison.
Both local tickets are retired. Never use these seeds for evaluation.

## First divergence

The last command finds NSArray but no _NSLog. N02 needs to supply that
export and a guest framework. L15-4 at 11a55a12 has no Foundation TBD.
The N02 declaration gap is covered by the local extern in hello.m.
tests/Foundation.h covers missing headers. tests/provider.c combines
R01 dispatch and pool hooks, R03 literal identity and N02 array, string
and formatting behavior in one guest library. It borrows one element,
assumes ASCII and handles only %@. No objc4 initialization, CF bridging
or ownership claim. No SDK or external code imported.

Proposed N02-1-1 in integration/rung7 after N02/R03/R01 and L15-4:
stage distinct providers and slides in C06, link their actual interfaces,
and support variable log prefixes and write boundaries in the wire oracle
with A08/E07. Independent grading and index publication remain pending.
