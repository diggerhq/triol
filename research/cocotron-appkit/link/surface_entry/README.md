# CPU surface ownership on the single-task C05 profile

This opt-in provider builds on #787 db6641f7. The default CPU surface still
uses calloc. With TIROL_SURFACE_ENTRY, an eligible surface stores its actual
pixels in the one #808 purgeable allocation. The byte count reported to the
caller stays unchanged. MIG 4800 rounds up to one or two 16 KiB pages at the
provider's request. MIG 3825 retains a read-write shared entry for that entire
mapping. Base and plane pointers refer to those pages. The destructor unmaps
the pages and drops the entry and its own task reference. A cleanup invariant
failure traps in this research profile.

If storage is larger than 32 KiB or the window or entry is unavailable, the
surface keeps its normal CPU behavior on heap storage. Ownership returns
KERN_NOT_SUPPORTED there. Only a live token for the allocating task with
graphics tag 4 and options 0 is eligible. The caller keeps its token.
No cross-task transfer, port lookup, remote mapping or GPU sharing.
The CPU purge operation remains local and does not implement VM volatility.

## Signed storage check

Use the C05 toolchain, LLVM 21.1.8 and absent output directories. SERVER is
a checkout of #808 021ee710187648716d2af9417946321c7c64f474. Reuse its
existing --l04 output as BUILD or generate it once.

```sh
git -C "$SERVER" fetch origin fe3f3748a11626ccb31a5bbc39399d17de40b3fc
python3 -IB "$SERVER/runtime/start/harness/entry_owner/check.py" "$BUILD" --l04
python3 -IB check.py "$SERVER" "$BUILD" "$OUT"
```

The signed freestanding guest uses the same pixels, allocation, ownership and
release code as the provider with heap fallback disabled. Both layouts exited
37 with 445 EL0 traps and zero EL1 traps. Stock returned 46. The test writes
through the CPU plane and the returned VM address in both directions, checks
zeroed reuse and stale handles for 40 iterations, exhausts names to force a
3825 failure, then allocates a bi-planar surface and checks the task uref
balance. No second process or independent VM alias is involved.

## Strict provider and dynamic caller

From this directory use the configured #787 Darling tree, a strict SDK root
with #806 libsystem_kernel and a fresh directory.

```sh
python3 -IB build.py "$DARLING" "$SDK" "$OUT"
```

The script verifies the SHA-256 of Darling api.m and excludes its final
unconditional ownership routine. Only surface.m.o defines the replacement.
The 46-name retry783/sf expanded list is pinned by digest. Including #787
identity.m in the same image avoids a slide at the reserved 0x180000000.
The final 48 names add IOSurfaceGetID and IOSurfaceSetOwnershipIdentity.
The 47-name omission must fail only on the latter. The five additional #699
GPU exports are outside the pinned expanded list. The default build is unchanged.

For dynamic replay reuse the signed #808 Foundation layouts with #806. Replace
the IOSurface image at its existing install name and slides with OUT/IOSurface,
omit identity.dylib and use OUT/client as main. Keep both pages starting at
0x180000000 free. Expect one `surface entry` line and exit 37, with stock
exit 46. The client exercises three release/recreate cycles, stable IDs,
a concurrent heap fallback surface, lock/unlock, bad arguments and stale token.
The strict link and signed storage check are separate from this SDK replay.

Interface facts come from Darling 2e20fd3d IOSurfaceRef.h and WebKit
30ac25c3 WTF/wtf/spi/cocoa/IOSurfaceSPI.h and WebCore/platform/graphics/cocoa/IOSurface.mm.
See #808 for XNU and MIG pins. Darling source remains external and GPL-3.0-or-later.

## CPU callback exports

Use the existing output of `build.py` from #811 e5093ef6 as OUT. Supply
the same strict SDK and a fresh CPU_OUT. This step relinks only IOSurface
and a small ARM64 binding probe. It leaves OUT and the SDK untouched.

```sh
python3 -IB cpu_exports.py "$OUT" "$SDK" "$CPU_OUT"
```

The script pins the original 48-name API, checks that only `surface.m.o`
defines the five extra names and writes the sorted union to
`CPU_OUT/IOSurface.api`. The new `CPU_OUT/IOSurface` must preserve the
install name and ordered dependencies. The probe links against each
image alone. The original must miss exactly the five names in
`omit-cpu.log`. The new image must satisfy all five as strong bindings
to ordinal 1. The SDK replay reported SHA-256 prefixes `b40dba05` and
`71ad90cb`, 48 and 53 exports, and a 352-byte increase.

The existing CPU copy path handles `_IOSurfaceSetGPUCallbacks`,
`_IOSurfaceGPUDidWrite` and `_IOSurfaceGPUDidWriteMemory`.
`_IOSurfaceGetDMABuf` and `_IOSurfaceIsShared` still return false.
The link check measures symbol availability only.
