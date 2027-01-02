# runtime/linker: C03 controlled dylib loader

This crate loads an arm64 Mach-O executable and its dylibs into a test address space, following an
A12 link plan (`runtime/plan`). It maps each segment with A06 (`kernel/memory`), applies every
rebase and bind, runs initializers exactly once in plan order, and resolves exported symbols for a
call. ELF is not handled here, and no ELF code is in `src/`.

The library is `no_std` + `alloc`, `forbid(unsafe_code)`, and has no external crates.

## What it accepts

- Only what A12 plans, plus a measured allowlist of ignored load commands: `LC_SYMTAB` (0x2) and
  `LC_BUILD_VERSION` (0x32), plus optional `LC_UUID` (0x1b). Each image may have one 24-byte
  UUID command. Its 16 payload bytes carry no identity or trust decision.
- C03-2 permits one 16-byte command of each kind per image. `LC_SOURCE_VERSION` (0x2a)
  is opaque. `LC_FUNCTION_STARTS` (0x26) and `LC_DATA_IN_CODE` (0x29) must each name
  a range inside both the file and the single file-backed `__LINKEDIT` interval. Empty
  ranges may start anywhere in that interval or at its exclusive end. The loader never
  decodes these payloads or uses them to authorize execution.
- Pass an intact A12 plan. Before mapping, the loader checks each stored image's ignored IDs
  in order, including repeats, and walks the declared command area to check metadata sizes and bounds.
  A12's unsupported mechanisms are refused even when a caller supplies a stale plan.
- C03-3 parses one 16-byte `LC_CODE_SIGNATURE` (0x1d) per image under the same
  file and link-edit bounds. Its range must be disjoint from dyld streams, chained fixups,
  exports, symbol and string tables, relocation records, function starts and data-in-code.
  Only a K08-verified main can carry the range into `Program.images[i].signature`.
  Both ordinary profiles refuse unverified signatures before mapping. Invalid metadata yields
  `image_mismatch` before mapping. A12 can reject malformed command framing earlier.
- C03-3-1 profile for both `load` and `load_c05`: one optional 80-byte
  `LC_DYSYMTAB` (0xb) requires a single 24-byte `LC_SYMTAB`. The local, external
  and undefined symbol ranges must fit its symbol count. The nlist_64 and string
  tables and all six auxiliary arrays must fit the file, including the starting
  offsets of empty ranges. Contents are opaque. Invalid ranges report
  `image_mismatch` naming `LC_DYSYMTAB` before mapping.
- Segment starts and sizes must be granule-aligned, inside the user VA range, with file bytes inside the image and
  valid protections. Only mapped `__LINKEDIT` may end mid-page. Round its mapping
  up to the granule and zero-fill after filesize. File bytes must still fit the
  declared vmsize, and padding cannot authorize fixups, symbols or initializers. A zero-protection segment (`__PAGEZERO`) is reserved, not mapped. Images may
  not overlap each other or a reserved range.
- The plan is checked against the bytes: segments are re-parsed and must equal bytes plus slide.
- A12 normally caps decoding at 65,536 fixups per image. C03 normally applies that
  limit to the whole plan as well. With signature enforcement and the aliases
  profile together, C03 accepts up to 196,608 total fixups by default.
  A large store in that same verified profile permits 274,432 total.
  On a 64-bit host this allows up to 2,144 KiB of slot addresses for duplicate
  checks and 6,432 KiB of applied fixup triples. These figures exclude the
  plan and image bytes. Only signed dylibs in that large profile may
  exceed 65,536 decoded actions, up to 69,632. C03 checks their signatures
  and repeats planning before mapping.
- Every fixup must be 8-byte aligned and inside a writable mapped segment of its own image. A rebase
  must point inside its own image and a bind inside the image it came from. An unresolved bind is
  allowed only when weak, with value 0. Anything else fails with `fixup_escape` before any page is mapped.
- In the aliases profile the loader recomputes the full plan against the store.
  It reuses the validated bytes for each planned image and checks the store for
  earlier run-path matches. Chained weak lookups, executable run paths and
  initializer offsets require this profile and an exact match to the new plan.
  For verified C++ RTTI name rebases in dylibs, bit 63 identifies a non-unique name.
  The mapping check uses the unmarked address and the guest receives the marked
  value. The loader tests read back the vtable, marker and name at two slides
  and reject a forged marker before mapping.
- Initializer pcs must be in executable mapped code of their image.

## Commands

```sh
runtime/linker/check.sh           # fmt, tests, no_std build, no-ELF grep, check.py; exit 0 = pass
MUTATE=1 runtime/linker/check.sh  # also run mutate.py (30 source mutants, all must be killed)
cargo test --locked               # tests/load.rs and tests/a12.rs (host)
python3 -I check.py               # fixture hashes, llvm-objdump cross-check, outcome vector
python3 -I fixtures/gen.py OUT    # regenerate fixtures and OUT/manifest.json
```

check.sh needs Rust 1.85 or later, python3, llvm-objdump (skip with `TIROL_LINKER_NO_LLVM=1`) and the
`aarch64-unknown-none-softfloat` target. Tested with Rust 1.90.0 and LLVM 21.1.8.

## Fixtures and vector

`fixtures/gen.py` is an original, deterministic writer of three images: `/bin/tlink`, which depends on
`/usr/lib/libtwo.dylib` and `/usr/lib/libtlink.dylib`; `libtwo`, whose `_two_get` tail-calls
`_tl_get` through a bound pointer; and `libtlink`, whose initializer increments `_tl_counter` and
whose `_tl_get(x)` returns `x + counter` through a rebased pointer. The executable initializer
records the counter, and `main` returns `_two_get(seen + 40)` = 42. Negative cases drop a library,
add a strong bind to an absent symbol, add an unknown command or corrupt signature metadata.
The signed case adds opaque bytes to the executable and libtlink. Both profiles must
refuse a signed main or dependency before mapping. The enforced C06 fixture in
`integration/signatures/guest.sh` checks the recorded main range at both slides.

C03-1 and C03-2 tests in `tests/load.rs` extend the base images in memory, including distinct UUIDs at
two layouts, all eight metadata combinations, boundary ranges, malformed headers and stale plans. Rejections must leave page
and frame counts unchanged and emit no hardware actions.

Bytes are generated under `target/` at test time and never committed; `vectors/v0.json` pins their
sha256, the expected `llvm-objdump` view and the expected outcome of each case.

## L04 integration probe

From `runtime/linker` with clang and ld64.lld on PATH, build the unchanged L04 dylib
with the signed C03-3 caller and the empty C caller from I02-eval #340.
Test the latter both as linked and after #340's caller-only rounding step.
The tests are opt-in because they require this build.

```sh
python3 -IB l04.py
cargo test --locked l04_ -- --ignored --nocapture
```

Both ordinary entry points refuse the signed L04 dylib for all three callers. Its
`__LINKEDIT` has declared size 0xa760 (`Mapped.len`) and occupies 0xc000
bytes of zero-initialized mapping at a 16 KiB granule. The L04 signature
remains at file offsets 139888..141152. No dylib bytes are rewritten.

## Limits

- Code runs on a test-only A64 interpreter (`tests/common`) that honours page permissions through
  A06. This is a test double, not evidence of execution at EL0 on a guest CPU.
- Lazy binds are bound eagerly, as the plan resolves them. The dylinker path is recorded only.
- No Mac is available, so nothing is compared with native dyld.
- When an A06 mapping fails part-way, the caller must destroy the address space.

### A12-1-1 · C05 TLV handoff

After `load_c05` or `plan_and_load`, inspect each `Program.images[i].tlv_v0`.
Existing images without descriptors yield `None`. For `Some(TlvV0)`,
`descriptors` is the slid guest VA of `count` contiguous 24-byte records.
The ordinary fixup loop has bound each first word to `__tlv_bootstrap`.
C05 can pass `template.va`, `template.init_size`, `template.total_size`,
`template.align_log2`, `descriptors` and `count` to L01 before initializers.
The mapped template contains fixed-up initial bytes and zero-fill. C03
allocates no live thread block and does no registration. Noncontiguous
descriptor arrays and arrays overlapping the template fail before mapping.
For externally supplied TLV plans, C03 re-plans from the same immutable
store and slides to detect dropped, redirected or forged binds. This check also runs on the protected launch path.

`tests/tlv.rs` builds protected libSystem with clang and ld64.lld and checks both
bound thunks against llvm-nm. The optional I02 probe uses that same provider
without filling in missing imports. It currently stops at `__DefaultRuneLocale`
during planning. No jq instructions execute.

```sh
export JQ="$(research/targets/acquire.sh jq-1.8.2-macos-arm64 /tmp)"
cargo test --locked --manifest-path runtime/linker/Cargo.toml --test tlv jq_host_load -- --ignored
```
