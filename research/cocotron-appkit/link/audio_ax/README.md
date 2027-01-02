# AudioObject and AX on a device-free C05 guest

This opt-in experiment uses original Apache-2.0 code. It replaces only the
test fixture in the C05 launch graph. No framework is installed.

Interface references are Darling [AudioHardware.h and AudioHardwareBase.h](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/CoreAudio/include/CoreAudio)
and [HIServices](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/ApplicationServices/HIServices).
Darling's AudioHardware.cpp uses PulseAudio and optional PipeWire. Neither
backend runs here. The [pinned WebCore](https://github.com/darlinghq/darling-webkit/tree/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebCore)
call sites motivate these checks.

- platform/audio/mac/AudioHardwareListenerMac.cpp reads the global main
  process activity and default output properties. PAL/pal/spi/cf/CoreAudioSPI.h
  defines prun. Report inactive, an unknown output ID and an empty device
  list. A follow-up query on ID zero fails. Listener operations refuse
  non-null tokens with unop without taking ownership. No playback,
  recording, block lifetime or notification delivery is tested.
- platform/audio/mac/AudioSessionMac.mm reads the frame range before
  writing a clamped UInt32 to `fsiz` (global, main). A range read on ID
  zero fails before the write. Only a successful write would update the
  cached size and notify observers. The probe exercises the setter directly.
- platform/mediastream/mac/CoreAudioCaptureUnit.mm conditionally writes a
  UInt32 for voice activity detection (input, main) and returns false on
  error. This probe provides no capture device or voice detection.
- accessibility/mac/AXObjectCacheMac.mm reads the untrusted client type
  and ignores the return from enabling the secondary thread. Keep that
  mode disabled in any integration. This probe reports not implemented
  on enable, unlike Darling's unconditional success. The process-wide
  override follows the client values in PAL/pal/spi/mac/HIServicesSPI.h.
  No assistive client connects. The override setter and extra queries
  exercise the provider independently of release-build demand.

## Property writes

The six-argument AudioObjectSetPropertyData ABI in AudioHardware.h takes
the input byte count by value and a const data pointer. The only object
is the system (ID 1). Writes return `!obj` for other IDs, `nope` for a
missing address and `who?` for unknown properties, scopes or elements.
For recognized properties, qualifiers and missing required data return
`nope`, and an incorrect byte count returns `!siz`. Well-formed writes
return `unop` even for the current value or the empty device list. No
payload is read or modified. The client checks the input and reads the
default output again after attempting to change it.

## Reproduce

From this directory with LLVM 21.1.8, the repository Rust toolchain,
Python 3.12 and qemu-system-aarch64, choose an absent output path.

```sh
python3 -IB check.py "$OUT"
```

The strict omission link must miss the exact ten exports. The signed
client, provider and C04 libSystem use the stock C05 fixture interpreter
and signature verification. Both layouts entered with 36
pages, wrote one success marker and exited 37. Logs stay in OUT.

## WebCore relink

Replace the earlier audio/AX provider (42143dc4) with
`$OUT/libc05fix.dylib` in each link that uses it. Keep all other inputs
fixed. The only added export is `_AudioObjectSetPropertyData`. Linking
the new client against the earlier provider object misses only that name.


From the original build directory supply the expanded 42-name baseline
clang++ command (including its output, all WebCore/PAL objects and prior
providers, without an undefined policy). Use an unwrapped compiler.

```sh
python3 -I "$HERE/delta.py" "$OUT" "${LINK[@]}"
```

The checker records both strict failures and requires the removed names
to equal the intersection with the provider. It rejects a different
baseline count. Compare baseline.names with the archived names if
available. A count alone cannot establish input identity. The full link
was unavailable on this checkout. The ten probe imports are not a
measurement of the remaining WebCore set.

## Isolated CoreAudio packaging check

Reuse the OUT from check.py and choose a new SPLIT directory. From here run

```sh
python3 -IB package.py "$OUT" "$SPLIT" ../../../../runtime/start/target/debug/tstart
```

The 105 ui_draw image paths contain no CoreAudio framework. The original
fixture has all ten exports in /usr/lib/libc05fix.dylib. The experiment
uses Darling's version A CoreAudio layout and relinks the same provider.o
twice with disjoint export lists. It checks install IDs, ARM64 exports and
the unchanged client.o's chained imports. The positive link uses
`-F$SPLIT/System/Library/Frameworks -framework CoreAudio` plus the four-name
SPLIT/libc05fix.dylib. Removing each provider independently must miss
exactly its own names. Signed s1 and s2 runs passed with 39 pages, one
success marker, exit 37 and zero EL1 traps (combined baseline 36 pages).

This is a device-free subset. It installs nothing. Before any SDK replay,
inventory the actual target closure for an existing CoreAudio install ID,
reexports and other providers. Preserve any additional exports. Relink
consumers that bind AudioObject to the old install ID. Replacing just the
dylib would break their two-level bindings. Never load both libc05fix
variants together.
