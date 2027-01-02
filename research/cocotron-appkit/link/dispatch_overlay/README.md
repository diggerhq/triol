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

Build link/l04.sh from the repository root into L04 as documented in
[the SDK recipe](../README.md). From the root of a separate 2de99d8d
checkout build the kernel with no live worker peers.

```sh
mkdir "$BUILD"
C05_WORKER=1 C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_SAMPLE_FILES=1 \
  sh runtime/start/harness/build.sh "$BUILD"
KERNEL="$BUILD/kernel.elf"
```

Back in research/cocotron-appkit run the positive and negative controls
separately. The checker requires exit 37 even for known failures.

```sh
bash link/dispatch_overlay/timed.sh "$L04" "$OUT/veneer"
queues "$OUT/timed" --timed "$OUT/veneer/timed.dylib"
queues "$OUT/packed" --packed-control
queues "$OUT/future" --timed "$OUT/veneer/timed.dylib" --future
```

At libdispatch +0x2b4a0, `bfi x1,x8,#32,#32` puts nanoseconds in
the high half of the public mach_timespec_t argument. The original
reply.dylib +0x2304 sets x16 to -38 and immediately executes svc.
One trace had x0=0x507, x1=0x004b2d6e00000000 and x2=0xd. The raw
trap expects seconds in w1 and nanoseconds in w2. The opt-in wrapper
splits the argument and tail-calls the existing trap with all 962 exports
preserved. Both layouts returned early (22) with the original wrapper and
passed the 5 ms timeout (37) with the split. Both used the identical client
e08314853625ca6244af9fedf17146efec973c971984adfde75baa302822ef34.

Future delivery remains blocked. Both layouts passed the timed wait then
exited 23 without the 10 ms callback within 200 ms. A separate trace on
the #723 drawing kernel showed workq_kernreturn(0x400, ptr, 24, 0)
succeed, then workq_open and workq_kernreturn(0x20, 0, 1, 0x2000000)
return ENOSYS. No callback is synthesized.

## Host preflight

Use the [pinned closure](../cf_overlay/README.md) with its original kernel
dylib. Keep the broad diagnostic graph out of the guest.

```sh
python3 -IB link/cf_overlay/plan.py "$ROOT" "$TPLAN" "$TSTART" \
  "$DARWIN/libswiftDarwin.dylib" "$OUT/base/libswiftDispatch.dylib"
```

Both planners on both layouts stopped at /usr/lib/swift/libswiftObjectiveC.dylib
with 124 disjoint images totaling 117,384,416 bytes.
