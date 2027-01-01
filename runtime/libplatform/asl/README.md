# L06-1-1 CLI variant

Run `runtime/libplatform/asl/check.sh` on x86-64 Linux with glibc, Python 3,
clang and llvm-nm. Before #382 merges, fetch the read-only input once
(`git fetch origin pull/382/head`). After merge the two files in ../src
suffice. prepare.py verifies both hashes and emits simple.c and platform.h
in a build directory. Compile that simple.c **in place of** L06-1's simple.c
with this directory on the include path. No other production object changes.
The parent build still selects the original until coordinator integration.

The CLI uses the default [asl(3)](https://www.manpagez.com/man/3/asl/)
mask through Notice (0–5). Raw messages get a final LF if needed and an
optional program prefix. Structured sends retain L06-1's bracketed text,
use the last Level (default Notice, malformed suppressed), and consume the
handle even on suppression. No facility routing, daemon, remote control,
or public libasl client API. Writes inherit L06-1's best-effort error policy.

The formatter uses exact binary64 expansion, nearest-even rounding and C
locale punctuation. The Linux snprintf oracle includes glibc's alternate
%g carry behavior (e.g. %#.3g of 999.99 gives 1.e+03). No non-default
rounding modes, long double or %a. As in L06-1 use trusted format strings
and reasonable field sizes. host.c supplies Linux mapping adapters and
forces short writes to the real fd. stderr.txt is the exact byte oracle.

Coordinator integration after #382 must update tests/host.c too.
The %f at line 523 lacks a double and expects literal text, and
asl_stub_drops_messages asserts zero writes. Neither runs on this variant.

Original Apache-2.0 code. Sources are the pinned Tirol interfaces, public
asl(3) filter semantics and Linux printf observations. No imported code.
