# L09: Blocks runtime (libsystem_blocks)

Tirol's `libsystem_blocks.dylib`: a **Tirol-original** runtime for clang `-fblocks`
programs. It provides `_NSConcreteStackBlock`/`GlobalBlock`/`MallocBlock` (plus the
Auto, Finalizing and WeakBlockVariable isa arrays), `_Block_copy`, `_Block_release`,
`_Block_object_assign`, `_Block_object_dispose`, the ARC hook `_Block_use_RR2`
(retain, release, destructInstance), and `Block_size`, `_Block_has_signature`,
`_Block_signature`, `_Block_use_stret`, `_Block_layout`, `_Block_extended_layout`,
`_Block_tryRetain`, `_Block_isDeallocating`. It is written from the Block ABI in clang's
*Block Implementation Specification*. Nothing is taken from Apple's libclosure or from
compiler-rt's BlocksRuntime.

```sh
./check.sh   # dylib build + inspection, guest run on K02 in QEMU, planted-bug controls
```

| Path | What |
|---|---|
| `src/Block.h`, `src/Block_private.h` | Public interface; ABI layouts and flags (Tirol names) |
| `src/runtime.c` | The runtime (imports only `malloc`, `free`) |
| `src/unsupported.list` | Declared entry points that trap `T0 UNSUPPORTED` |
| `tests/` | Portable tests: the same source builds on a Mac against `<Block.h>` |
| `harness/` | EL0 runtime for the guest run only: checking allocator (poisons frees, no reuse, live count), write/exit/kill, tiny printf |
| `guest/` | Guest kernel: L07's K02 probe boot and loader, copied (brk `0x4c09` for stubs) |
| `tools/` | `dylib.py`, `build_guest.sh`, `run.py` (QEMU + grading), `mutants.py`, `gen_unsupported.py`, link stub |
| `vectors/` | Pinned guest transcript (raw T0 and decoded), Mac capture procedure |

## Semantics

- Heap blocks and heap `__block` variables keep a reference count in flags bits 1..15,
  in steps of two. A count that reaches the mask latches: the object becomes immortal
  and is never freed early. Updates use CAS loops.
- The first heap capture of a `__block` variable moves it to the heap with two
  references (the heap block, and the stack frame's `_Block_object_dispose` at scope
  exit) and points the stack copy's `forwarding` at it. Later captures share it.
- `BLOCK_FIELD_IS_OBJECT` goes through the retain/release hooks installed by
  `_Block_use_RR2` (no-ops until then). `destructInstance` runs on a heap block after
  its dispose helper and before `free`. `BLOCK_BYREF_CALLER` assignments are plain stores.
- Stack and global blocks are not counted. `_Block_copy` of a global block returns it.

## Evidence (guest, QEMU TCG)

Launch 1 (`tests/blocks.c`): global and stack blocks, copy identity and sharing,
`__block` sharing after a copy (`x=211`), an escaped counter, nested blocks, two heap
blocks sharing a variable, a 204-byte `__block` struct, a heap block copying a nested
block, signature `v8@?0`, and `live_delta=0` after each step. Launch 2
(`tests/objects.c`): captured `__attribute__((NSObject))` objects, retained once per heap
copy, released with it, destructInstance once per freed block, `__block` objects not
retained. Launch 3: `_Block_use_GC` → `T0 UNSUPPORTED 3 block_use_gc`.

Planted bugs (`tools/mutants.py`). Each must fail the pinned transcript *and* show up in
the run as a FAIL line or a fault:
`NO_FORWARDING` (the brief's negative control: fails `x == 211`), `NO_COPY_HELPER`,
`BYREF_LEAK`, `NO_REFCOUNT` (use after free faults), `NO_RETAIN`.

## Stubs

- **No Mac reference**: the Mac transcript was not captured (no Mac in this ticket).
  `vectors/mac-reference.md` has the commands. The guest runs the same test source
  built for ELF. It is not the same Mac-built binary.
- **No dyld (L02 not on main)**: the runtime is linked statically into the EL0 image. The
  Mach-O dylib is built and inspected, and `dylib.py` checks that Mac-target objects
  of the tests import only symbols it exports, but nothing loads it.
- **`harness/crt.c`** stands in for libsystem_malloc and libsystem_c.
- **Guest kernel** is L07's K02 probe, not the Tirol kernel.
- **Unsupported**: `_Block_use_GC`, `_Block_use_GC5`, `_Block_use_RR` (GC-era and old
  hooks). Whether the target macOS still exports them is not verified.
- **Not tested**: C++ `__block` objects with constructors (the `BLOCK_BYREF_HAS_COPY_DISPOSE`
  keep/destroy path is exercised only by the `__block` NSObject variable in `tests/objects.c`), ARC `__weak`
  captures (need an ObjC runtime), and contention (no guest threads).
