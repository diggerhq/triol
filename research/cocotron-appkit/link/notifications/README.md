# Native UserNotifications subset

From research/cocotron-appkit, use the L15 cache, Darling source tree,
signed SDK root, unchanged ARM64 Ghostty slice and a fresh directory.
The optional standalone replay uses the [draw inputs](../ui_draw/README.md)
and stock kernel. No app bundle or SwiftUI image enters this guest.

```sh
python3 -IB link/notifications/check.py "$CACHE" "$SRC" "$SDK" "$THIN" "$OUT"
python3 -IB link/notifications/replay.py "$LAYOUT" "$RUNTIME" "$TSTART" "$KERNEL" "$OUT"
```

The build uses Darling 2e20fd3d framework sources under their original
license in the external checkout. It leaves that tree intact. Only the
scratch settings source drops the initializer that assumes authorization.
NSObject zero initialization gives NotDetermined and NotSupported.
Center.m uses the pinned header's assign delegate. Clear it before releasing
the delegate. Registration copies the category set. Completion handlers
run synchronously outside locks. There is no policy UI, daemon or delivery
transport. Authorization and submission report POSIX ENOTSUP, no request
is enqueued, and removal sees an empty delivered collection. Pending
request APIs, badges and notification presentation are outside this subset.

The signed provider exports exactly six Objective-C classes and two action
identifiers at Ghostty ordinal 23. The checker matches 21 selectors in the
slice and client against compiled methods. Omitting the framework fails on
exactly eight names. The provider and client have 26 and 27 strong imports.
Both standalone layouts passed at 6,384 pages and exit 37. The client
checks copied content, sound, category replacement, delegate identity,
settings and six callback invocations.

In a separate host check, adding this framework to the #748 input set
gave 121 images and 117,199,744 bytes. Both layouts stopped at
/usr/lib/swift/libswiftCoreFoundation.dylib in tplan and signature-verified
tstart. This does not establish Ghostty launch or system notification delivery.
