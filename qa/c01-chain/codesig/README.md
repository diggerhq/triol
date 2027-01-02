# C05-1-1 · Refusal before mapping

Run `qa/c01-chain/codesig/check.sh` on Linux with Git, Bash, Python 3.10+,
Clang, ld64.lld, Cargo and host Rust. It exports the four dependency crates
and the C05 alignment helper from the printed Git revision into a temporary
directory. No SDK, guest, network or installed Mach-O libraries are needed.

The two executables come from the same arm64 object. The data pointer gives
the planner a chained rebase without external symbols. A classic empty bind
stream instead hit A12's "bind stream without DONE". As in C05, only the
unsigned image gets its final __LINKEDIT memory size rounded to 16 KiB.
The ad-hoc signed output stays byte-for-byte intact. The parser checks the
command lists and signature extent. This tests command refusal order, not
whether that image could otherwise load or whether its signature verifies.

The host calls the ordinary `load_c05` used by `runtime/start/src/launch.rs`
with an intact A12 plan and fresh A06 space per case. The two slides include
C05's 4 GiB main-image bias. The v0 records in `observed.txt` give the test
vectors and observed hashes (LLVM 21.1.8, Rust 1.99.1, Python 3.14.11,
x86-64 Linux). Linker versions can change hashes and entry offsets.
The control must map its entry page. The signed run must have no live pages
and no map events, even if a loader undoes a mapping. The temporary mutant
must fail that same check with the same command and image at both slides.
A crash or different refusal fails the suite.

Original Apache-2.0 assembly, parser and test harness. Interface sources are
the repository's v0 contracts, A12 Mach-O layout, C05 launch tests and C03
loader. LLVM generates both images locally. No binary is checked in.
K08 enforcement and guest execution are outside this host test.
