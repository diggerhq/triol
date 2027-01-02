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
- accessibility/mac/AXObjectCacheMac.mm reads the untrusted client type
  and ignores the return from enabling the secondary thread. Keep that
  mode disabled in any integration. This probe reports not implemented
  on enable, unlike Darling's unconditional success. The process-wide
  override follows the client values in PAL/pal/spi/mac/HIServicesSPI.h.
  No assistive client connects. The override setter and extra queries
  exercise the provider independently of release-build demand.

## Reproduce

From this directory with LLVM 21.1.8, the repository Rust toolchain,
Python 3.12 and qemu-system-aarch64, choose an absent output path.

```sh
python3 -IB check.py "$OUT"
```

The strict omission link must miss the exact nine exports. The signed
client, provider and C04 libSystem use the stock C05 fixture interpreter
and signature verification. On 500aa2e3 both layouts entered with 36
pages, wrote one success marker and exited 37. Logs stay in OUT.

## Pending WebCore measurement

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
was unavailable on this checkout. The nine probe imports are not a
measurement of the remaining WebCore set.
