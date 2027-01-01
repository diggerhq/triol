# L07: libmalloc (malloc zones)

Tirol's `libsystem_malloc.dylib`: a **Tirol-original** implementation of the Darwin
malloc-zone interface (nano and scalable zones, zone registry, introspection,
`malloc_size`/`malloc_good_size`), running on K02's Mach VM through the kernelrpc
`mach_vm_allocate`/`mach_vm_deallocate` traps. No Apple source: A11 policy keeps APSL
code out of the repository and I04 (userland choice) had no decision when this started,
so it is written from public interface facts (the `malloc_zone_t` and
`malloc_introspection_t` layouts, range types, VM tags, the free-error diagnostic).

```sh
./check.sh        # dylib build + inspection, guest run on K02 in QEMU, planted-bug controls
```

## Layout

| Path | What |
|---|---|
| `src/malloc.h` | Public interface (Tirol's header, interface facts only) |
| `src/zone.c` | Zone registry (`malloc_zones`, `malloc_num_zones`), the `malloc_zone_*` and C API, the free-error diagnostic |
| `src/scalable.c` | Scalable zone: tiny (16 B quanta, ≤1008 B), small (512 B quanta, ≤15360 B), large (whole VM allocations); enumerator, check, statistics |
| `src/nano.c` | Default zone: nano (16 classes of 16 B, ≤256 B) with a scalable helper zone for the rest |
| `src/unsupported.list` | Declared entry points that trap `T0 UNSUPPORTED` (see Stubs) |
| `harness/` | EL0 runtime for the guest run only (syscall stubs, tiny printf, entry, link script) |
| `tests/` | Portable tests: the same source builds on a Mac against `<malloc/malloc.h>` |
| `guest/` | Guest kernel: K02's probe boot plus a loader for the EL0 image and the Darwin traps it uses |
| `tools/` | `dylib.py` (Mach-O build + inspection), `build_guest.sh`, `run.py` (QEMU + grading), `mutants.py`, `gen_unsupported.py`, link stubs (`.tbd`) |
| `vectors/` | Pinned guest transcript (raw T0 and decoded) and the Mac capture procedure |

## Zones

`malloc_zones[0]` is `DefaultMallocZone` (nano), `[1]` is `MallocHelperZone` (scalable),
as on the Mac. `malloc_create_zone` registers a new scalable zone with no name.
Every zone has an enumerator that reads through the caller's `memory_reader_t` (local
reader when NULL) and reports in-use, region and admin ranges; `check` verifies the
region bitmaps, free lists (no two adjacent free blocks) and statistics.

Freeing a pointer a zone does not own, an interior pointer, or the same block twice
prints the Mac's diagnostic to fd 2, calls `malloc_error_break` and `abort()`s.

VM tags: nano 11, tiny 7, small 2, large 3, metadata 1.

## Limits

- Zone locks are `__atomic` spinlocks, untested under contention: the guest has no threads yet.
- Region sizes: tiny 1 MiB, small 8 MiB, nano arenas 1 MiB (up to 4); pages are filled lazily by K02.
- K02's guest limits (32 map entries per map, 128 resident pages) shape the test: at most 12 large blocks live, large blocks touched only at their edges.
- `malloc_zone_pressure_relief` returns 0 (nothing cached to release). Purgeable zones and memory are unsupported.
- Size-class boundaries above 1008 B are Tirol choices; the Mac's are not pinned (see `vectors/mac-reference.md`).
- The diagnostic prints thread id 0: there is no pthread (L-series) yet.

## Stubs

- **Unsupported entry points** (trap `movz x16,#id; brk #0x4c07`, reported `T0 UNSUPPORTED <launch> <name>`): `malloc_zone_print`, `malloc_zone_print_ptr_info`, `malloc_zone_log`, `malloc_make_purgeable`, `malloc_make_nonpurgeable`, `malloc_zone_enable_discharge_checking`, `malloc_zone_disable_discharge_checking`, `malloc_zone_discharge`, `malloc_printf`, `malloc_default_purgeable_zone`. Introspection `print`, `log`, `discharge` and the task variants are NULL in Tirol's zones.
- **Imports are link-time stubs** (`tools/stubs/*.tbd`, names only): the dylib is not loaded by dyld in this ticket (C05), so the guest run links the same sources statically with `harness/crt.c`.
- **`harness/crt.c` stands in for libsystem_kernel/libsystem_c**: `mach_vm_allocate`/`deallocate` go straight to the kernelrpc traps (-10/-12) as Libsyscall's fast path does; `abort` is `kill(getpid(), SIGABRT)`.
- **Guest kernel** is a probe on K02's boot path, not the Tirol kernel: fixed pid 100+launch, SIGABRT ends the launch (`T0 SIGNAL n 6`), no signal delivery.
- **Mac reference**: not captured (no Mac allowed). `vectors/mac-reference.md` gives the capture commands.
- **I04**: not on main; this assumes a Tirol-original libmalloc. If I04 picks an APSL import, this is replaced, not patched.
