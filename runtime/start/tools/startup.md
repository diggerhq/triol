# Trace signed C05 startup

Run from runtime/start with the C05 toolchain. For the standalone controls use
a fresh build directory and put LLVM's bin directory on PATH.

    b=$(mktemp -d)
    cargo build --locked --bin tstart
    sh guest/build.sh "$b"
    sh fixtures/build.sh "$b"
    sh harness/build.sh "$b"
    python3 -IB tools/test_startup.py "$b"

For a framework run use the matching harness kernel and the original tstart
arguments for the strict store. Replace the tstart executable, --aliases,
--verify-signatures and --out DIR with the following prefix. DIR must be new.

    python3 -IB tools/startup.py --timeout 60 KERNEL DIR

Append --main, --image, --interp, slides and remaining launch options as usual.
Pass --catalog FILE before KERNEL if needed. Use trusted immutable input files.
Every --image needs LC_CODE_SIGNATURE. C05 verifies the signed main and its
loaded dependencies. The separate C05 interpreter retains its own shape checks.
No fallback providers are added. A loader refusal prints JSON and skips QEMU.

Inspect DIR/startup.json alongside serial.txt and calls.log. Entries are in
execution order. Offsets are relative to the named mapped region. The tracer
reads main from the staged TSH0 handoff and watches initializer PCs and dyld
indirect call return sites. It matches X30 on entry to the return PC observed
later. An unreturned initializer identifies the last open call. The trap itself
may be in another image. next_expected alone gives no evidence of entry.
An unexpected entry stops attribution. This assumes C05's single initial thread
and ordinary A64 BLR calls. Missing trace records or a timeout can also leave
a call open. Keep raw register logs local.

Zero exit means all planned initializers returned, main was entered and the
kernel reported an exit. Inspect the reported guest status separately.
On Debian trixie LLVM 19 both slide sets returned two constructors and exited
37. The C05_ROUTINE control omits the earlier setup call and trapped before
main in libc05fix.dylib at __TEXT+0x444 (EC 0x3c). Unsigned mains, unsigned
libraries and a changed signed library were refused before boot. These are
fixture results only.
