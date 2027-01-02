# Combined L04 timing image

Run `bash research/cocotron-appkit/link/l04.sh "$OUT"` from the repository
root with a fresh absolute output directory and LLVM 21.1.8. The build
retains all reference digests and checks the 962 exports of the combined
image. It uses the public Mach timespec unpacker from the timed variant,
the compatibility assembly without the sleep refusal, and nanosleep.o.
The raw Mach trap remains unchanged.

Run the signed timedwait.py recipe in README.md. With the original
one-second C05 guard and w2 poisoned to 13, reply and sleep exit 11 on
both layouts, timed and combined exit 37. This compares the same caller
across four images. Use the matching timedwait.c for the kernel under
test because its upper-bound refusal check depends on the kernel limit.

## Real SDK client

Use a separate SDK copy. Replace only usr/lib/system/libsystem_kernel.dylib
in the copy with OUT/obj/combined.dylib. Avoid writing through a symlink
to the reference image. HEADERS is Darling's configured MacOSX.sdk,
SDK is the absolute copy path. From this directory run

```sh
clang -target arm64-apple-macos14 -O2 -fblocks -Wall -Werror -DDARLING \
  -isysroot "$HEADERS" -c combined_wait.c -o "$OUT/wait.o"
ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$SDK" \
  -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
  --error-limit=0 -pagezero_size 0x4000 "$OUT/wait.o" \
  "$SDK/usr/lib/libSystem.B.dylib" -o "$OUT/client"
```

Run this client under the signed C05 worker/display harness with the
ui_draw image slides and Foundation dependency closure. Keep the signed
client identical and vary only the kernel library in the launch graph.
On both layouts the sleep-only library exited 4 (early semaphore timeout),
the timed-only library reached the nanosleep refusal (BRK 0x4c04), and
the combined library exited 37. This checks a 50 ms timeout, a consumed
signal and a 50 ms libc nanosleep. Separate timing probes measured
50.35/50.31 ms for dispatch and 50.71/50.58 ms for nanosleep.

The library does not extend the kernel wait limit or schedule callbacks.
With kernel bc4a92a5 the empty five-second wait completed on both layouts.
The Network resolver client still timed out awaiting queue finalization.
