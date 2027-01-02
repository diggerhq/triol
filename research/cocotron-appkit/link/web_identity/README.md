# Local surface IDs and web encoding defaults

Two opt-in ARM64 providers for the CPU surface experiment. No installation or
WebCore feature changes. Original Apache-2.0 code using interface facts from
[Darling 2e20fd3d](https://github.com/darlinghq/darling/tree/2e20fd3d/src/frameworks)
(IOSurfaceRef.h, CarbonCore TextEncodingConverter.h, TextCommon.h and MacErrors.h).
The consumer is [WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source/WebCore),
including PAL/pal/text/mac/TextEncodingRegistryMac.mm.

* IOSurfaceGetID assigns a nonzero process-local ID on first use. The object
  lock serializes first access and an atomic counter prevents reuse across
  objects. The association lives with the surface. Exhaustion returns zero.
  No lookup across processes, Mach handle transfer or task ledger accounting.
  IOSurfaceSetOwnershipIdentity remains unresolved. A private heap buffer
  cannot establish a transfer to the supplied task token.
* TECGetWebTextEncodings provides one preferred legacy encoding for classic
  US and UK regions (Windows Latin 1) and Japan (Shift JIS). This limited
  policy supports PAL's one-slot query. Unknown regions return
  kTECMissingTableErr so PAL can choose its own fallback. No claim of a
  complete historical region table.

## Reproduce

Use LLVM 21.1.8, QEMU aarch64 and the signed ui_draw inputs on 500aa2e3.
RUNTIME contains install/lib/swift, LAYOUT is the original s1.args JSON,
SDK is the strict library root and DARLING the configured source tree.
Choose absent output directories. The last check.py argument is optional.
Omit it for the stock pinned surface or pass the expanded IOSurface from
the verified 42-name run (digest checked). Both passed.

```sh
python3 -IB check.py "$RUNTIME" "$LAYOUT" "$SDK" "$DARLING" "$TSTART" "$KERNEL" "$OUT" "$SURFACE"
python3 -IB delta.py "$REPORT" "$OUT" "$LINKS"
```

Each omission must miss only the excluded symbol. Each signed layout must
print one marker and exit 37. The client allocates real surfaces and checks
stability, uniqueness across release and recreation, encoding capacity,
error cases and region selection.

Use only a trusted local REPORT. The second script invokes the command in
combined.argv.json under cwd.txt with the original 1,113 objects, #783 at
42143dc4 and #784 at 3f9f6a9d. It pins the sorted combined.names digest.
The original sf4 and retry783 42-name sets agree after removing the single
Mach-O prefix. Both contain both CoreDrag calls, both IOSurface calls and
TECGetWebTextEncodings. Replaying sf4 against the recovered files matched
all 34 direct baseline input hashes. Only the two surface and Carbon images
have separate preserved copies for that comparison.

Strict link failures measured 21, 20 with identity, 20 with encoding and
19 together. Only the named imports disappeared. No new undefined names.
The remaining set has SHA-256
`42cb6444fca78d2e58916a1ff5c0c625a683d13323109d09d4c672fa8cc3aa5d`.
No WebCore execution was possible.
