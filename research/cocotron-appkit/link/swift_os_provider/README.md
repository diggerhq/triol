# Objective-C logging provider for the Swift os experiment

Standalone research for [#653](https://github.com/diggerhq/triol/pull/653).
Keep all outputs outside the guest store. Run here with a fresh work path.

```sh
scratch=$(mktemp -d)
python3 -IB check.py "$scratch/provider"
```

Requires Python 3, Clang with modern Objective-C ARC, GNUstep Base with
libobjc2, LLVM tools, LLD and the [R01 build prerequisites](../../../../runtime/objc).
Tested on x86-64 Linux with Clang 21.1.8, GNUstep Base 1.29.0, libobjc2 2.3
and LLD 19.1.7. Use `--host-libs /path/to/libgnustep-base.so /path/to/libobjc.so`
for libraries outside the linker search path. Pass `--objc /path/to/libobjc.A.dylib`
to reuse a built R01 instead of fetching its pinned headers and rebuilding.

## Ownership and results

* The factory returns a retained OS_os_log instance. NSObject supplies ARC
  behavior. The only ivar points into the private, process-lifetime
  [L10](../../../../runtime/oslog) pool. Releasing the wrapper frees the
  Objective-C object. L10 remains single-threaded with 64 slots. At
  #653 revision a035837b, equal label pairs share a slot, including when
  the pool is full. Earlier L10 revisions consume a slot per creation.
* Invalid labels and pool exhaustion return an owned wrapper around L10's
  disabled handle. Queries return false and emission produces no bytes.
  This fallback is a provider policy. Allocation failure traps.
* The Linux ARC client drops the first reference, logs through a copy,
  then requires the weak observer to clear. Keeping an extra owner must
  change exit 0 to 71. Both runs require exactly the following stderr line,
  including its newline, despite attempted writes through disabled objects.

```text
v=0|info|dev.tirol|startup|none|startup complete
```

* The ARM64 provider links strictly against R01 and L04. Omitting R01
  fails on NSObject. Only the class, metaclass and three logging functions
  are public. The test does not execute Darwin code or resolve R01's own
  dependencies.

## Optional overlay checks

Pass `--swift-source /path/to/checkout/research/cocotron-appkit/link/swift_os`
from #653 at a035837b to use that checkout's L10 for both builds and run
the Swift client. The ARC test fills 64 distinct pairs, checks an overflow
pair and requires 100 more uses of the first pair to stay enabled. Swift
repeat mode must emit exactly 101 identical records, including the last
reuse after exhaustion. Linux Swift sees an opaque C pointer and leaves it to process exit.
The Objective-C client independently tests lifetime. Pass `--overlay /path/to/os.o`
with the ARM64 object from that revision's check.py build step to verify
that strict overlay linking without Swift Core fails only on swift_release,
swift_bridgeObjectRelease and String.utf8CString. These optional checks
are specific to that revision. No Swift Core implementation is supplied.

Original Apache-2.0 code using public Objective-C interface facts and
existing repository sources. GNUstep libraries are host test dependencies.
No external source or binaries are included.
