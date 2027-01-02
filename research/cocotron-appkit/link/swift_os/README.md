# Ghostty 1.4.0 Swift os overlay

Research only. Keep the diagnostic image out of the guest store.
From this directory on x86-64 Linux run

```sh
python3 -IB check.py --download
```

Omit the flag with the [verified Ghostty cache](../../../../integration/ghostty)
or pass `--thin /path/to/ghostty-arm64`. Tested with Swift 6.4.2, Clang 21,
LLVM tools and LLD 19, QEMU user mode 11.1.2, Python 3 and 7zz.
The probe checks the pinned slice SHA-256 and compares all eight strong
ordinal 44 imports with imports.txt and the Mach-O export trie. The names
come from the [corpus matrix](../../../v2-demand/matrix.tsv). Additional
compiler exports include the nominal descriptor and metadata itself.

## Observations and tests

Offsets below are relative to 0x100000000. Inspect with llvm-objdump -d
and llvm-objdump --macho --indirect-symbols on the pinned slice.

* At 0x24d8 main requests Logger metadata with x0 zero via stub 0x8ec9dc.
  It reads the value witness table at metadata minus eight, then size at
  table plus 64. At 0x26b4 the buffer helper tests the non-inline bit.
  The failure path uses initializeWithCopy at 0x25a0, logObject at 0x25a4,
  fault at 0x25ac and the destroy witness after 0x2618.
* Logger is a resilient Swift struct containing one strong reference.
  Swift emits the accessor, descriptor, witnesses, indirect initializer
  and retaining getter. Bridge.h declares the external object type and
  creation ownership. It supplies no Objective-C class implementation.
* The ARM64 harness embeds the linked image, rebases its internal constant
  pointers and executes the accessor and level getters. It checks completion,
  struct kind, descriptor identity, size, stride, alignment and flags.
  QEMU returned 0, then 71 with size zero and 72 with error routed to fault.
  No external object or runtime address is supplied.
* The five direct calls to the Swift os_log stub at 0x8ec9b8 pass
  __swiftEmptyArrayStorage via 0xf7df00 and pointer-backed literals at
  0x90f8d0 or 0x911390. The overlay accepts this no-argument form, checks
  for embedded NUL and percent bytes and sends a two-byte empty argument
  header. Other formats trap. The Linux client uses real C handles from
  [L10](../../../../runtime/oslog), checks the exact emitted line and
  requires SIGILL for a formatted argument.

The diagnostic library declares current and compatibility versions 1.0.0,
matching the client minimum. The checker reads both fields from LC_ID_DYLIB.
A Linux regression emits 100 records with identical labels, fills the
64-pair table, then verifies one more record with the original labels.
The Linux bridge uses the disabled handle for rejected or excess labels.
Darwin still requires a provider that returns a valid retained object
even when logging is disabled.

## Limits

The Swift compiler uses a temporary retargeted Linux standard library
interface with a back-deployment annotation and two x86 Float80 bodies
removed. This is toolchain-specific. Strict linking fails. Dynamic lookup
leaves Swift string and release routines, Objective-C retain/release,
os_log_create, _os_log_impl and the lazy binder unresolved. L10 C handles
cannot serve as Darwin Objective-C objects. An ARC-compatible logging
provider is needed before testing construction, copies, destruction,
logObject and emission together on Darwin. No guest launch or ABI parity
claim. Original Apache-2.0 work from public API facts, pinned import and
instruction observations, and repository code. No SDK or vendor bytes
are distributed.
