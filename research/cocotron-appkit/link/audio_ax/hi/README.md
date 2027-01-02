# Direct HIServices packaging control

Run from the original #815 HIServices link directory with unwrapped LLVM
21.1.8 and Python 3. Supply a new OUT. HI_FLAGS is the original expanded
ld64.lld argument array without the executable or -o and its path. Use the
original object order, -syslibroot, -dead_strip, -exported_symbols_list,
install name, signing flags and dependencies. The first positive link
must reproduce BASE byte for byte. Use only plain link arguments without
response files, side outputs or in-place edits.

```sh
python3 -IB "$LINK/audio_ax/hi/check.py" "$BASE" "$MARKER" "$FIXTURE" \
    "$AUDIO" "$SYSTEM" "$OUT" "${HI_FLAGS[@]}" --others "${OTHER_IMAGES[@]}"
```

* BASE is the nested HIServices image, SDK prefix 5ab014ff. retained.txt
  records its 24 direct exports including the remote token pair.
* MARKER is libTirolAXMarkers.dylib from ax_marker/build.sh at 4694df9a.
  Its eight names come from pinned Darling AXTextMarker.c lines 1–146.
  AXCodec uses the same symbols as WebCore. Replacing AXTextMarker.c.o
  with the dylib avoids a second private set of CF type registrations.
* FIXTURE is the #786 check.py output at 8ec1c67a. AUDIO is the six-name
  CoreAudio image from #819. SYSTEM is the target libSystem.B.dylib.
* OTHER_IMAGES lists the remaining thin ARM64 dylibs in the proposed
  closure, excluding the three providers and SYSTEM. Omit the old
  libc05fix entirely. The check rejects competing install IDs, visible
  or local definitions in symbol tables, and direct libc05fix loads.
  Only supplied images are checked. Stripped private definitions require
  object-level review.

Keeping the full marker object with #786 must produce exactly four
duplicate symbols. The corrected link replaces that object and exports
only the original 24 plus four AX functions. It checks all eight marker
imports, verifies no private markers or AudioObject definitions survive,
and checks direct two-level ordinals in the unchanged #786 client.
Substituting BASE must miss exactly four AX names. The original WebCore
link needs only the getter and secondary-thread enable call. Preserve
the separate marker image and use the new nested HIServices path directly
instead of libc05fix. ApplicationServices 31ca49b8 has no reexports.

Local strict ARM64 link only. A scratch reconstruction using the #815
RemoteAX object, pasteboard, process, icon and AX units and LaunchServices
with __LSCopyAccessibilityPort reproduced e46daef6 and produced 42df3ff7.
The six direct dependencies were checked. Separate negative runs adding
libc05fix or another marker image failed as expected. The local macOS 11
link warned about newer inputs. This does not verify the SDK's exact bytes,
its full closure, guest execution or remote accessibility behavior.

## Every launch needs the same signed marker provider

The SDK owner replayed 0669e80d against baseline 5ab014ff. The strict
1,113-object WebCore link gave cbb1dd3a, or d3970c79 with #823. Nested
HIServices bb2633f9 bound at ordinal 35, CoreAudio at 34 and the shared
marker image at 31. There was no libc05fix. Omitting the four added AX
exports left only the getter and secondary-thread enable unresolved.
Those ordinals are specific to that link. This was host evidence only.

HIServices now has a required LC_LOAD_DYLIB on
`/usr/lib/libTirolAXMarkers.dylib`. Include exactly one signed copy in
**every process loading this HIServices**, including AppKit-only launches,
helper processes and probes. Reuse WebCore's image. Map its CoreFoundation
and libSystem dependencies and check for slide collisions on each layout.
Omitting it should fail closure preparation. Do not add a private marker
object. AXTextMarker.c:80–98 registers two CF types once per image.
AXCodec.c:293–296 compares type IDs. Independent registrations can reject
a value created in a different image, even when the marker bytes match.

## Optional test-only codec bridge

To the command above insert `--codec "$DARLING" "$CF"` immediately after
OUT and before HI_FLAGS. DARLING is the configured 2e20fd3d source root
and CF the target CoreFoundation image. The normal 28-export output stays
unchanged. The extra two test images temporarily export one bridge into
their own hidden AXCodec. Neither image is a runtime replacement.

In a scratch signed closure run OUT/codec as main with the marker dylib
and the same dependencies on both layouts. Map only one test image at the
nested HIServices path per run. With OUT/private (baseline plus bridge),
expect exit 91 when both writes reject the foreign types. With OUT/shared
(updated HI plus bridge), expect one `marker codec passed` and exit 37.
The client creates both values through the public provider. HI checks
the tags, rejects truncated reads and decodes the complete bytes. The
client checks type, equality and endpoint contents after releasing the
range. Other failures return 100 plus the client source line. The local
test compiled and strictly linked both variants and checked the bridge
and eight client marker bindings. Guest results are pending.
