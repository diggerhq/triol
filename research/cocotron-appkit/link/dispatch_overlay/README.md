# Swift Dispatch standalone replay

From research/cocotron-appkit use the [drawing inputs](../ui_draw/README.md)
and [Combine build](../ui_observation/README.md). MOD is the observation
output with Combine.swiftmodule and COpenCombineHelpers/include. COMBINE
is the signed native Combine file. Use Swift 6.4.2, LLVM 21.1.8 and a fresh
absolute output directory for each invocation. The overlay uses Swift 5
language mode like the Combine build. Only the standalone probe boots.

```sh
queues() {
    dest=$1
    shift
    python3 -IB link/dispatch_overlay/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
      "$LAYOUT" "$TSTART" "$KERNEL" "$dest" "$THIN" "$MOD" "$COMBINE" "$@"
}
queues "$OUT/base"
```

The executable has 34 strong chained imports at ordinal 30. The weak
swiftDispatch FORCE_LOAD symbol has no chained site. A separate consumer
binds all 34 and four additional helpers for OptionSet and comparisons.
Omitting the overlay must leave exactly those 38 unresolved. The provider
binds 18 names from native libdispatch and 19 from Combine. The signal
source function is link coverage only.

Both signed layouts passed on the #723 drawing kernel at 5,654 pages and
exit 37. The checks cover immediate empty and signalled semaphore waits,
time arithmetic, queued cancellation and FIFO delivery including a generic
Combine Scheduler call and two past deadlines. The client explicitly drains
the main queue. This does not exercise an application event loop, signal
delivery, repeating timers, private layouts or every scheduling option.

## Public timed wait

Build link/l04.sh at #754 (4546ad4a) into L04 using the
[SDK recipe](../README.md). Use a separate checkout of #757 at
61abd3902e9b05b4e985e62bf9346d6dd18dc966 and an absolute BUILD path.
From that checkout's runtime/start directory use the default wrapped
Clang and LLVM 21.1.8 with Rust 1.90.0.

```sh
unset RUSTFLAGS
mkdir "$BUILD"
C05_WORKER=1 C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_SAMPLE_FILES=1 \
  C05_REPEAT=0 sh harness/build.sh "$BUILD"
KERNEL="$BUILD/kernel.elf"
```

The reference ELF digest was
0da9c7289bf5b0f409ca143e5685d69b9bb814b885862c4774e40ebf44972838
with the source at /tmp/kq38. Rust archive hashes can vary with checkout
location. Back in research/cocotron-appkit run these four cases.

```sh
queues "$OUT/timed" --timed "$L04/obj/timed.dylib"
queues "$OUT/packed" --packed-control
queues "$OUT/future" --future
queues "$OUT/combined" --timed "$L04/obj/timed.dylib" --future
```

At libdispatch +0x2b4a0, `bfi x1,x8,#32,#32` puts nanoseconds in
the high half of the public mach_timespec_t argument. The original
reply.dylib +0x2304 sets x16 to -38 and immediately executes svc.
One trace had x0=0x507, x1=0x004b2d6e00000000 and x2=0xd. The raw
trap expects seconds in w1 and nanoseconds in w2. The opt-in wrapper
splits the argument before the raw trap with all 962 exports
preserved. Both layouts returned early (22) with the original wrapper and
passed the 5 ms timeout (37) with the split. Both used the identical client
e08314853625ca6244af9fedf17146efec973c971984adfde75baa302822ef34.

The packed control alone requires exit 22 on both slides after the Swift
queue checks. It cannot be combined with --future. All positive cases
require exit 37 on both slides and the corresponding serial markers.
The future-only client matched the preserved binary
b96cba515a7703d1932d2b039f114b40467f066cc99d226f52ec9d1bbcdc4698.
Both future-only and combined runs printed `timer passed` and exited 37.
The probe schedules dispatch_after for 10 ms, drains the main queue in
a loop with a 200 ms deadline, and rejects absent or early callbacks.
This exercises a single delayed callback with explicit queue draining.

For a negative check, the same future-only client on #752 (98248db8)
exited 23 on both slides. The positive checker rejected that run.
On #755 (db9e2380) the worker reached kevent_qos but returned EAGAIN
on a blocking poll and trapped in libdispatch at +0xcf3c.

## Host preflight

Use the [pinned closure](../cf_overlay/README.md) with its original kernel
dylib. Keep the broad diagnostic graph out of the guest.

```sh
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART" \
  "$DARWIN/libswiftDarwin.dylib" "$OUT/base/libswiftDispatch.dylib"
```

Both planners on both layouts stopped at /usr/lib/swift/libswiftObjectiveC.dylib
with 124 disjoint images totaling 117,384,416 bytes.
