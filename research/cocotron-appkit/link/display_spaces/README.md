# CPU display identity and the local desktop

This optional build targets one C05 display and the #824 AppKit backend
built with `--cg-screen-id`. It has no window server, transitions, secondary
desktops, native fullscreen spaces or per-thread connection overrides.

## Strict replay

Run in this directory with Clang and LLVM 21.1.8. Use new absolute output
paths. Keep the retained objects and exact provider order in scratch.

1. `sh cross.sh "$fresh"` compiles the providers and a separate client,
   checks all six ARM64 names, and requires the no-provider link to fail on
   each. It reuses the existing `../gray/gray.c` constructor.
2. Add `uuid.o` to the existing ColorSync link. Preserve the export list
   and append `_CGDisplayCreateUUIDFromDisplayID` and
   `_TirolInstallDisplayCopy`. Do not link CoreGraphics back into ColorSync.
3. Add `spaces.o window.o gray.o` to the retained CPU CoreGraphics link
   with the updated ColorSync, keeping CGDirectDisplay.m.o, CGWindow.m.o,
   CGSServerSPI.m.o, the C05 CGS backend and all other inputs. If using
   an export list, append the five CoreGraphics lines of exports.txt.
   Keep strict two-level bindings, signatures and the new initializer.
   Check no old exports were lost. The installer is private to this pair of
   builds, though dynamically exported. The two window helpers stay hidden.
4. Link the client with the two new images, the existing #824 AppKit and
   the retained dependencies. For example, a second fresh directory can
   build the same objects and link in one invocation.

```sh
sh cross.sh "$second" "$SDK" "$ColorSync" "$CoreGraphics" "$AppKit" \
    "$Foundation" "$CoreFoundation" "$libobjc" "$libSystem"
```

Use the same command with stock providers in another directory as a
negative control. Verify the six names fail with those providers. Stage
the signed client in the existing first-window harness on both layouts.
Expected exit 37. Codes 41–48 identify application, screen ID, initial UUID,
retained UUID, gray, space, deferred window and ordered window respectively.
This tests state and ownership. It does not check rendered pixels.
For local tests set SWIFT to the Swift toolchain's lib/swift and run
`sh check.sh`. Only host.c supplies test inputs. It uses real Swift
CoreFoundation arrays, numbers, booleans and UUIDs.

## Source observations and assumptions

* Ghostty v1.4.0 macos/Sources/Helpers/Private/CGS.swift and
  Fullscreen.swift:428–435 use a retained array of integral IDs, mask 7,
  active-space equality and type user (0). QuickTerminalController.swift
  compares tokens across focus changes. NSWindow+Extension.swift rejects
  nonpositive numbers. NSScreen+Extension.swift takes a retained UUID from
  NSScreenNumber. CGSDefaultConnectionForThread is a binary import, with
  no explicit Swift call found. The C05 process has one default connection.
* Cocotron 28b9a60d CGSServerSPI.m:31–65 creates and resets the main
  connection. CGS.m assigns increasing connection numbers. The local space
  token combines this live connection and CGMainDisplayID. It has no
  claimed macOS numeric value. Zero indicates no space. Unknown types
  return UINT32_MAX. The caller must only query types for returned spaces.
  The process-local CGWindow.m:134–151,191–209,227–240 registry tracks
  assigned numbers through deallocation. Only the AppKit thread reads
  delegates. An invalidated TirolWindow loses its delegate. Hiding does
  not change desktop membership. Unknown positive IDs give no members.
  Malformed input, unsupported masks and off-thread queries return NULL.
  Only masks 5 and 7 are supported. The CF array owns its single number.
* Darling 2e20fd3d ColorSync.c:35–55 looks up CoreGraphics dynamically and
  treats display 0 as main. Instead, a CoreGraphics initializer publishes
  one callback before application code runs. No early call invents an ID.
  CGDirectDisplay.m:949–988 computes an owned UUID from the real screen
  identity and rejects unknown IDs. No guessed UUID or display constant
  enters the implementation.
* Original narrow declarations describe the ARM64 ABI only. No SDK,
  upstream source, generated binary or host test adapter is staged.
