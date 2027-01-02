# AppIntents default foreground policy

Ghostty 1.4.0 ARM64 has a GetTerminalDetailsIntent witness at 0x1000271e4
that branches to the default AppIntent.openAppWhenRun stub at 0x1008ec094.
The indirect symbol and GOT entry at 0x100f7b350 identify the getter. These
are static observations from LLVM on the slice pinned in integration/ghostty.
They do not establish a call during startup.

The getter returns false for the default policy. An overriding intent supplies
its own witness. This standalone implementation uses Swift's one-bit Boolean
payload and an explicit ABI name so it needs no SDK or Swift standard library.
It exports one of 165 required AppIntents names. The separate protocol
requirement descriptor ending in SbvgZTq, all other metadata, dispatch and
intent execution remain unsupported. No native comparison has been performed.

From this directory run `./build.sh /tmp/intents` for the signed ARM64
image or `./check.sh` for both C05 layouts. Use Swift 6.4.2, Clang, LLVM,
ld64.lld and the runtime/start test prerequisites. The test checks the exact
export, rejects a missing provider and calls through an independently compiled
Swift declaration from a synthetic client. The two pointers are opaque inputs,
not real protocol metadata. A true result exits 9 instead of 37.

## Experimental projected value

Use `./build.sh OUT --swift-core` to include IntentParameter.projectedValue.
This version imports swift_retain from /usr/lib/swift/libswiftCore.dylib.
The linker declaration supplies no code. The default build stays standalone.

The public declaration returns IntentParameter<Value>. Returning the same
instance is a compatibility assumption pending a native identity check.
Ghostty's six calls through stub 0x1008ec1c0 pass self in x20. For example,
0x100028b88 copies x1 to x20, and 0x10002a904 stores the returned x0.
Swift 6.4.2 targeting ARM64 macOS 14 with library evolution emits the same
symbol and a tail call to swift_retain for an original final generic class
with a computed property returning self. The result owns one reference.

The guest test gives x0 a distinct decoy and checks two objects, repeated
projection and balanced counts. Only the test uses a counter in place of
Swift core. A missing Swift core must stop loading. These checks do not
establish native identity, Swift object allocation or Ghostty startup.

## Explicit persistent identifiers

Use `./build.sh OUT --identity` for an isolated protocol experiment. The
default and --swift-core builds do not include this experiment. Ghostty's
ARM64 slice has 11 adjacent pairs of references to the PersistentlyIdentifiable
protocol and its static getter requirement, starting at 0x100f358a8.
These are imports 107 and 108. The new image also provides a dispatch thunk
for a caller with an explicit witness. It forwards the original arguments
and the two-word String result without inspecting or taking ownership of it.

The same C test runs against a host Swift compiler's protocol declaration
and the ARM64 guest image. It checks the relative context links, name,
requirement address, flags, slot selection, arguments and result words.
On Linux set HOST_CC=/usr/bin/cc if the toolchain wrapper links a different
host libc. Both guest layouts must reject the original standalone image.

This tests explicit witnesses only. A protocol with a default implementation
can have a nonzero fallback pointer in the requirement record. This experiment
provides none. The separate default identifier getter is unresolved. There
is no claim of native metadata parity, automatic conformance registration,
Swift String construction or execution of Ghostty.

## Opt-in AppEntity experiment

Run `./entity-check.sh` with Swift 6.4.2 on Linux. This builds a separate
library-evolution module and an independent generic client. It tests default
query dispatch, identifier conversion, optional unwrapping, suggested results,
missing and repeated identifiers, localized display titles and thrown errors.
The test links its own nonempty resource type only after checking that omission
fails. The declaration in FoundationInterface.swift is compile-only. No
Foundation implementation is supplied by the provider.

Run `./entity-arm64.sh CACHE CONCURRENCY_OUT NEW_DIRECTORY` with runtime/swift's
L15 cache and Darwin concurrency build. It emits a relocatable ARM64 object,
lists unresolved imports and checks the exact intersection with the Ghostty
AppIntents demand matrix. In particular, AppEntityMp is Swift-generated and
the three external Foundation metadata references must remain unresolved.
For a strength breakdown, intersect `matches` with column five of
`integration/ghostty/check.sh --swift-imports` where ordinal is 7 and column
four is required. The host intersection includes 70 required and 3 weak names.

This experiment leaves build.sh unchanged. Do not combine Entity.o with
Identity.o, which defines overlapping persistent identifier metadata. A
strict link requires a real Foundation provider and Swift runtime. The model
covers explicit persistent identifiers, text-only display values and queries
with explicit result types. It omits image payloads, execution policies,
automatic discovery and intent execution. Empty resolver defaults and the
associated type constraints are compatibility assumptions. Matching names
does not prove native witness layout or guest dispatch.

For integration, append the path to the generated `Foundation.swiftmodule`
as argument four to `entity-arm64.sh`. The compiler trace must identify that
exact module. Supplying the Foundation dylib and SDK root as arguments five
and six also requests a strict host link with the default foreground policy
and projected value. This mode first verifies failure without Foundation,
then checks that the linked image retains the entity matches and both
existing getters. It never links the test resource.

### UUID entity identifiers

With the shared Foundation sources from #857 and #855, run
`./uuid-check.sh /path/to/Localization.swift /path/to/UUID.swift` on Linux.
The client imports the UUID conformance through AppIntents. The test checks
the exact witness reference, an omitted-conformance link failure, canonical
round trips, malformed inputs and an interpolated display title.

Pass `--uuid` before CACHE in the ARM64 command when the supplied Foundation
module includes UUID. This adds one required witness. Conversion delegates
to Foundation's UUID initializer and uuidString getter. The uppercase
canonical spelling is a compatibility assumption pending native comparison.

### Enum display and entity properties

Use `--properties` in place of `--uuid` to include both UUID conversion and
the enum and property APIs. The Linux UUID check also runs a separate
property client and checks the combined object against 94 required and
three weak Ghostty names. It verifies missing AppEnum and setter symbols
when linking without the new sources.

String, integer and enum property wrappers hold per-instance values. The
outer optional distinguishes unassigned storage from an assigned nil.
Reading before assignment and requesting a missing case title currently
fail a precondition. The tested path sets each property before reading it
and provides a title for every case. No native fallback behavior or
automatic intent parameter resolution has been established.

### Intent dispatch and results

Use `--intent` in place of `--properties` with the same Foundation inputs.
Swift now generates the foreground policy getter, so this mode omits
Default.o. Projection.o still provides the independent projection getter.
The Linux object matches 123 required and three weak names. The UUID check
also runs a separate Swift 6 client through generic async dispatch, errors,
overrides, empty results, typed results and an explicitly returned nil.
Linking this client against the properties tier must fail at AppIntent.

This experiment uses a module-qualified type name as the identifier fallback
and a title-only default summary. Renaming a type or module changes the
fallback. Authentication policy is metadata only. There is no system intent
registration, authorization or invocation service. Native witness ordering,
defaults and result layout remain unverified.

### Parameters and media

Use `--parameters` with the same inputs as `--intent`. The Swift class now
provides its own projected value, so omit both Projection.o and Default.o.
The Linux object matches 157 required and three weak names. The separate
client checks optional defaults and assignment, projected identity, input
options, enum choices, range storage and summary key paths. Options and
ranges are metadata only. No UI, range enforcement or provider invocation
is implied. Required reads before assignment trap. Storage is unsynchronized
and intended for sequential use.

Use `--media` only with a Foundation module and library that also supply
URL and Data. Pass each additional Clang module directory with a separate
`--include DIR` after the mode and before CACHE. For example, from the guest
directory with absolute paths to the combined build inputs, run

```sh
./entity-arm64.sh --media --include "$URL_DIR" --include "$DATA_FILES_DIR" \
  "$CACHE" "$RUNTIME" "$FRESH" "$MODULE" "$FOUNDATION" "$SDK_ROOT"
```

The Linux UUID check uses tests/MediaValues.swift for this last step only.
It tests URL and byte retention and replacement of optional images.
The resulting 165 required and three weak name matches measure symbol
coverage only. The ARM64 script never includes those test types. This
mode adds stored image data to the resilient representation, so rebuild
the whole module together. There is no file access or image decoding here.
