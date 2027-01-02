# runtime/plan: A12 dynamic link plan

This crate takes the bytes of an arm64 Mach-O executable and its dylibs, addressed by path in the
guest image store, and produces a **pure link plan**. The plan covers:

- the main image, the dyld path and the LC_MAIN entry pc and stack size
- ordered dependency identities with their ordinals
- a slide per image
- every rebase and bind as a checked `(image, address, value)` action, with the symbol, ordinal, source image, and weak or lazy flags
- initializer order (dependencies first, main last)
- per image, its thread-local variables: sections, template and descriptors (A12-1, see below)

It maps and executes nothing. When a mechanism is unsupported, the planner returns the first one it
meets as a typed error that names the image and the detail. It never falls back to a host symbol,
reads no file it was not given, and does not use the dyld shared cache.

The library is `no_std` + `alloc` with no dependencies (`src/`). `tplan` is a std CLI over it.

## Commands

```sh
runtime/plan/check.sh      # everything below; exit 0 = pass
cargo test --locked        # unit tests + tests/fixtures.rs (host)
python3 -I check.py        # fixture hashes, llvm-objdump cross-check, vector comparison
python3 -I fixtures/gen.py OUT   # regenerate fixtures and OUT/manifest.json
tplan --main /bin/tplan --image /bin/tplan=OUT/base/tplan \
      --image /usr/lib/libtplan.dylib=OUT/base/libtplan.dylib \
      --slide /bin/tplan=0x8000 --slide /usr/lib/libtplan.dylib=0x200000000
tplan --survey FILE        # list every unsupported mechanism in one image
```

`tplan` exits 0 for ok, 1 for fail, 2 for unsupported and 64 for a usage error. It prints v=0 JSON with
lower-case hex strings. check.sh needs Rust 1.85 or later, python3, llvm-objdump and the
`aarch64-unknown-none-softfloat` target, and curl to fetch jq 1.8.2 (see the jq case). Tested with
Rust 1.90.0 and LLVM 21.1.8.

## Fixtures and vector

`fixtures/gen.py` is an original, deterministic writer of the smallest well-formed thin arm64 images:
an executable `/bin/tplan` and the dylib `/usr/lib/libtplan.dylib`. They use LC_MAIN,
LC_LOAD_DYLINKER, LC_LOAD_DYLIB, LC_ID_DYLIB, opcode or chained fixups, an export trie, one
`__mod_init_func` pointer each, rebases, strong, weak and lazy binds, and a bind addend. The binaries
are never committed. `vectors/v0.json` pins their sha256 and the expected outcome of each case.
`check.py` cross-checks the fixtures with llvm-objdump, an independent reader: at slide 0 it must
report the same rebase and bind locations and symbols as the plan, and it must reject both
bad-bounds fixtures too.

| Case | Expected |
|---|---|
| base_nonzero_slide | ok: exact entry, init order and 9 fixup values at slides 0x8000 / 0x200000000 |
| chained_nonzero_slide | ok: same plan through LC_DYLD_CHAINED_FIXUPS; `_tp_sub` has no lazy bind |
| weak_dylib_absent | ok: an absent LC_LOAD_WEAK_DYLIB and its weak import bind to 0 |
| unresolved_strong_import | fail `unresolved_symbol` `_tp_absent in /usr/lib/libtplan.dylib` |
| missing_dylib | fail `missing_dylib` `/usr/lib/libabsent.dylib` (no host fallback) |
| cycle | unsupported `dependency_cycle` with its path |
| bind_out_of_bounds | fail `fixup_bounds` segment 2 offset 0x4000 |
| rebase_into_text | fail `fixup_bounds` segment 1 offset 0x1000 (not writable) |
| rpath_dependency | unsupported `relative_dylib_path` `@rpath/libtplan.dylib` |
| flat_lookup_ordinal | unsupported `flat_lookup_ordinal` `_tp_add` |
| misaligned_slide | fail `bad_slide` |
| file_only_segment | ok: a `__DWARF` segment with vmsize 0, filesize 0x100 and prot `---` is listed with vmsize 0 and never mapped; the rest equals base_nonzero_slide |
| file_only_past_eof | fail `malformed` `segment bounds`: the file-only segment's file range ends past the file |
| vmsize0_mapped | fail `malformed` `segment bounds`: vmsize 0 with file bytes and `r--` access, vmaddr inside `__DATA` |
| flat_namespace | ok: no `MH_TWOLEVEL`; every bind has `"lookup":"flat"`. `_main` and `_tp_add` (ordinal 1) come from the executable, which is first in load order |
| flat_unresolved | fail `unresolved_symbol` `_tp_absent in flat namespace` |
| flat_weak_lookup | unsupported `weak_lookup_ordinal` (ordinal -3 in a flat image) |
| tlv_nonzero_slide | ok: two descriptors (offsets 0x8, 0x20), `__thread_data` 0x10 + `__thread_bss` 0x20, template init 0x10, total 0x30, align 2^4; thunks bound to the lib's `__tlv_bootstrap` |
| tlv_chained_nonzero_slide | ok: the same TLV record through chained fixups, with a rebase inside `__thread_data` |
| tlv_no_flag | fail `bad_tlv` `descriptors without MH_HAS_TLV_DESCRIPTORS` |
| tlv_wrong_thunk | fail `bad_tlv` `thunk not bound to __tlv_bootstrap` (second thunk binds `_tp_add`) |
| tlv_offset_past_template | fail `bad_tlv` `descriptor offset past template` (offset 0x30, size 0x30) |
| tlv_init_funcs | unsupported `tlv_init_functions` |
| tlv_no_bootstrap | fail `unresolved_symbol` `__tlv_bootstrap in /usr/lib/libtplan.dylib` |

The Rust tests also cover these host cases:

- slide misalignment
- a dylib at slide 0 overlapping `__PAGEZERO`
- image overlap and addresses past 2^47
- a non-PIE executable with a slide
- install name mismatch
- survey output
- truncation and byte flips, which never panic
- any access bit on a vmsize-0 segment with file bytes, a file-only section outside its
  segment's file range or of a type other than `S_REGULAR`, and a flat bind ordinal past the
  dependency list

## Thread-local variables (A12-1)

An image with `MH_HAS_TLV_DESCRIPTORS` is planned, not refused. For each such image the plan holds
`tlv` (JSON: `images[i].tlv`, absent for images without TLV), the contract for C03, C05 and L01:

```json
"tlv": {"count": 1,
        "template": {"va": "0x…", "init_size": "0x…", "total_size": "0x…", "align_log2": 2},
        "vars": [{"section": "__DATA,__thread_vars", "va": "0x…", "size": "0x18"}],
        "data": [{"section": "__DATA,__thread_data", "va": "0x…", "size": "0x…"}],
        "bss":  [{"section": "__DATA,__thread_bss",  "va": "0x…", "size": "0x…"}],
        "descriptors": [{"addr": "0x…", "offset": "0x…",
                         "thunk": {"symbol": "__tlv_bootstrap", "from": 1, "value": "0x…"}}]}
```

- All addresses are slid. `template` is null only when the image has no data or zerofill section.
- `template.va..va+total_size` is the per-thread block's image, from the lowest `__thread_data` or
  `__thread_bss` to the end of the highest. The first `init_size` bytes (through the end of the
  last `S_THREAD_LOCAL_REGULAR` section) are copied, after this image's fixups are applied; the
  rest is zeroed. `align_log2` is the largest section alignment (at most 12, else unsupported
  `tlv_alignment`).
- Every descriptor's thunk word is an ordinary bind in `fixups` to `__tlv_bootstrap`, with no
  addend; `from` names the exporting image. Its key word is 0 and its offset is inside the template.
- C03 maps these ranges like the rest of the image. C05 calls L01's
  `tirol_tlv_register(template.va, init_size, total_size, align_log2, vars[0].va, count)`
  once per image, after binding and before initializers (argument order as in
  `runtime/tlv/guest/tlv.h`). Registration then replaces the thunk words. None of that is in this
  crate.
- `bad_tlv` (with a `why`) fails a misaligned, overlapping or cross-segment template, data outside
  the file, a fixup in zerofill or on a descriptor's key or offset, a descriptor section that is
  not a multiple of 24, misaligned or not writable, a key other than 0, an offset past the
  template, and a thunk that is unbound or bound to another symbol.

**jq.** check.py plans the jq 1.8.2 release binary (`research/targets/manifests/jq-1.8.2-macos-arm64.json`,
fetched by check.sh into `target/` and never committed). jq alone fails `missing_dylib`
`/usr/lib/libSystem.B.dylib`: the planner has no libSystem. With a **test-only stand-in** libSystem
(generated by `gen.py --stub` exporting exactly the names llvm-objdump lists as jq's imports, slid
to 0x200000000) the plan is ok, all 1367 fixups equal llvm-objdump's, and the TLV record equals
one read independently from the load commands and section bytes: one descriptor at 0x1000c4ac8,
offset 0, a 4-byte `__thread_bss` template with align 2^2.

check.sh also builds three mutant planners (one descriptor dropped, total size +8, bss counted as
initialised) and requires check.py to fail on each.

## Unsupported mechanisms (reported, never approximated)

- **Header:** `cpu_subtype` (other than ARM64_ALL), `file_type`, `header_flags`, `weak_definition_coalescing`, `encryption_info`, `non_pie_slide`
- **Load commands:** `load_command` (unknown), `lc_unixthread_in_dynamic_profile`, `lc_rpath`, `relative_dylib_path` (@rpath, @loader_path, @executable_path, relative), `reexport_dylib`, `upward_dylib`, `lazy_load_dylib`
- **Fixups:** `mixed_fixup_formats`, `rebase_type`, `bind_type`, `threaded_bind`, `flat_lookup_ordinal`, `weak_lookup_ordinal`, and `chained_fixups_version`, `chained_import_format`, `chained_symbols_format`, `chained_pointer_format`, `chained_multi_start`, `chained_high8`. Supported: DYLD_CHAINED_PTR_64 and 64_OFFSET, import format 1, no high8 in strict mode.
- **Exports:** `export_reexport`, `export_stub_resolver`, `export_flags`
- **Init and term:** `init_func_offsets`, `mod_term_funcs`
- **Thread-local:** `tlv_variable_pointers` (S_THREAD_LOCAL_VARIABLE_POINTERS), `tlv_init_functions` (S_THREAD_LOCAL_INIT_FUNCTION_POINTERS), `tlv_alignment` (> 2^12), `tlv_export` (a thread-local export in a trie)
- **Graph:** `dependency_cycle`

Hard failures are `malformed`, `missing_dylib`, `not_a_dylib`, `not_an_executable`,
`install_name_mismatch`, `too_many_images`, `unresolved_symbol`, `bad_ordinal`, `fixup_bounds`,
`too_many_fixups`, `duplicate_fixup`, `rebase_target_outside_image`, `bad_slide`, `image_overlap`,
`bad_initializer`, `bad_entry` and `bad_tlv`.

## Host-only large dylib diagnostics

Build with `cargo build --release --locked --bin tplan`. From the SDK input directory,
use the release binary for both the single-image survey and the closed graph.

```sh
"$TPLAN" --aliases --large-dylibs --survey WebCore-x/WebCore
"$TPLAN" --aliases --large-dylibs --main /Applications/Ghostty.app/Contents/MacOS/ghostty "${images_and_slides[@]}" >plan.json
```

Supply the existing `--image PATH=FILE` and `--slide PATH=0xHEX` pairs for every image.
Space slides by mapped segments, including zero-fill. For a zero-based dylib the next
base must clear the highest segment end rounded up to 16 KiB. WebCore-x at
`0x3ec000000` or `0x9ec008000` spans 67,362,464 bytes. Allow `0x4040000` bytes,
or leave the next higher 64 MiB slot empty. Overlaps still fail.

The CLI accepts 160 images totaling at most 384 MiB. The existing 16 segments per
image and 47-bit VA checks apply. The host plan charges at most 786,432 raw fixups
including weak overlays before any allowed duplicate pairs collapse. The host uses
the large-store aliases budgets below with 45,056 trie nodes for dylibs carrying
`LC_CODE_SIGNATURE` to accommodate WebKit. Such dylibs over 64 MiB may reach 65 MiB, 122,880 trie nodes, 2,048
bytes per export name or re-export rename, and 225,280 raw fixups per dylib.
Executables retain the 64 MiB ceiling. The host survey reports structural errors
from the trie and fixup decoders and lists unsupported mechanisms without resolving
dependencies. Neither operation checks signatures or establishes guest fit.
The flag is unavailable in tstart and leaves C03 and ordinary planning unchanged.

## Limits

The ordinary decoder stops at 65,536 raw actions per image. Aliases planning
with an opted-in large store accepts up to 69,632 in a dylib carrying
`LC_CODE_SIGNATURE`. Classic rebases, binds and lazy binds share one counter.
Chained fixups use the same limit. The separate weak overlay stream keeps
its original bound. The command selects a parsing budget only. Signature
verification belongs to C03.

The same large-store aliases policy allows 36,864 export trie nodes per
dylib carrying `LC_CODE_SIGNATURE`. Ordinary walks keep the 32,768-node
limit. Both reject repeated offsets, names over 1,024 bytes and paths
deeper than 128 edges. The full ARM64 JavaScriptCore trie had 33,819
nodes and 22,277 distinct terminals. The signed C05 regression adds 32,768 exported
functions to its fixture library and checks both layouts, the ordinary
budget, an unsigned library and a modified signed page.

A12 accepts up to 128 load commands and 64 dependency commands per image,
and normally up to 80 distinct images including the executable. Only
aliases planning with a store opting in via `Store::large_store` allows
160 images. Strict planning retains 80 even for such stores. Repeated paths still
use one image. The signed text client with Foundation and CFNetwork needs 72
images before adding the interpreter. Reachability uses three 64-bit words per row. C03 and C05 have separate
mapping and store limits. Re-export resolution remains unsupported.

A single 24-byte `LC_ENCRYPTION_INFO_64` with zero padding and an in-file
range is inactive only when `cryptid` is zero. The parser checks the range
even for an empty interval and rechecks it when the loader parses the bytes.
Nonzero IDs remain unsupported. No bytes are decrypted or rewritten.

- The planner refuses dependency cycles, which dyld accepts.
- The caller chooses the slides. An unlisted image gets slide 0, and for a dylib that overlaps the
  executable's `__PAGEZERO`, so the plan fails with `image_overlap`.
- Lazy binds are planned eagerly, with `lazy: true` kept as information.
- **File-only segments** (F08-1). A segment with vmsize 0, filesize > 0 and no access in initprot
  or maxprot, such as Go's `__DWARF`, must lie inside the file. Its sections must be `S_REGULAR`,
  with their bytes inside the segment's file range; their addresses are ignored. It appears in the
  plan with `vmsize` 0, and a loader must not map it. No fixup can land in it, since it is not
  writable. Any other segment with filesize > vmsize is still `malformed segment bounds`.
- **Flat namespace** (F08-1). In an image without `MH_TWOLEVEL`, each bind with ordinal 1..n, 0, -1
  or -2 resolves to the first loaded image, in load order (the main executable, then
  breadth-first), that exports the symbol. The ordinal is kept but does not choose the image.
  The action carries `"lookup":"flat"`, and `from` names the image that won. Two-level plans have
  no `lookup` key. Ordinal -3 is still `weak_lookup_ordinal`, and an ordinal past the
  dependency list is still `bad_ordinal`. Ordinal -2 in a two-level image is still
  `flat_lookup_ordinal`. The lookup at run time belongs to L02; this plan only says which
  image the same search finds among the images it was given.
- Code signatures, symtab, dysymtab and other non-linking commands are recorded under `ignored_commands` and not validated.
- Dynamic entry still needs independent user-mode startup; the plan does not define a register convention.
- No Mac or ARM KVM was available, so there is no comparison against native dyld. Every fixture is synthetic; no Apple-built binary was used. The jq case uses the public jq release binary as read-only data.

## Sources

The format constants come from the public Mach-O and dyld format as commonly documented. They were
checked only by running LLVM's llvm-objdump (21.1.8) on these fixtures. No Apple or LLVM source was
copied or opened, and there is no dependency. See `PROVENANCE.json`.

### Opt-in whole-dylib re-exports

Use `plan_with_reexports(store, req)` or put `--reexports` first in a
`tplan --reexports --main ...` command. Default planning and survey still
report `reexport_dylib`. This is a planner experiment. C03 must independently
validate indirect providers before enabling guest loading.

A dylib's LC_REEXPORT_DYLIB adds a required edge. A two-level lookup starts at
the ordinal's image and searches local exports first, then only re-exported
children depth-first in command order. Each image is visited once per root.
The bind keeps its ordinal and records the final provider in `from`. Flat
lookup retains load order. Cycles, upward loads, individual export-trie aliases
and weak coalescing remain unsupported.

On fresh Darling 2e20fd3 rebuilt via #430, the echo closure had 40 distinct
files including dyld. Nine digests differed from the archive. Using #430's
record.py closure, omit the separate interpreter from tplan's image list,
supply the other 39 files at their install names, and use the slides from
launch(). Repeat with the pinned jq 1.8.2 arm64 executable as main in place
of echo. Both default plans stop at libSystem.B.dylib (reexport_dylib).
Both opt-in plans stop at libsystem_malloc.dylib (upward_dylib).
LLVM reports LC_LOAD_UPWARD_DYLIB targeting /usr/lib/system/libsystem_c.dylib.
Neither plan reaches guest entry.

### Experimental upward dependencies

`tplan --upward --main ...` and `plan_with_upward(store, req)` extend the
re-export profile for analysis only. A dylib's LC_LOAD_UPWARD_DYLIB is a
required ordinal-bearing dependency. Bind lookup uses the target's exports
and explicit re-exports. Upward edges do not publish symbols to other
clients. Only initializer precedence reverses. The executable runs its
initializers last. This is a bounded policy, without a native parity claim.

The planner checks reachability on both the ordinary load graph and the
initializer precedence graph (at most 160 nodes). It can schedule a cyclic
group only when ordinary loads alone connect every member in both directions,
no member has an initializer, and there are no self edges or internal
re-exports. External prerequisites still run once. A back edge on one branch
cannot hide an initializer on another. Default and re-export-only profiles
continue to reject ordinary cycles and upward loads.

The host check also generates a reduced model of the Foundation startup
graph measured in the I02 builds. It keeps CFNetwork and Security's
upward Foundation loads fixed and varies the return loads from
CoreAutoLayout, MobileGestalt, LocalAuthentication and CryptoTokenKit.
Only the all-upward combination schedules all 12 constructors. The
client binds through its fourth dependency, Foundation, to a named
CoreAutoLayout reexport. Removing the reexport must fail resolution.
These synthetic images model the load directions, selected ordinals and
constructor counts. They do not execute framework code or model the full
Ghostty dependency graph.

For the fresh #430 build, include upward commands in the inventory. Three
references to /usr/lib/libobjc.A.dylib require the final objc target
(src/external/objc4/runtime/libobjc.A.dylib), plus libc++.1 and libc++abi.
The 43-file store includes the interpreter. For tplan supply the other 42
at the original 16 MiB slide spacing. An independent load-command walk found
a 23-image ordinary component, unchanged by reversing upward edges, with no
initializer slots. Only libSystem.B and libc++.1 have initializer slots.
Both unmodified echo and jq stop earlier in parsing libsystem_c.dylib
(weak_definition_coalescing). Thus the real graph measurement and synthetic
cycle tests are separate evidence. No guest execution is implied.

### Classic weak-definition analysis

`tplan --weak` / `plan_with_weak` extends the upward profile for dylibs with
MH_BINDS_TO_WEAK and classic dyld info. A nonempty weak stream must describe
pointer slots already covered by a matching local rebase or ordinary bind to
a weak export at the exact original address. A unique strong definition wins,
otherwise the first weak in load order wins. The resulting bind identifies
the final provider. Repeated identical primary writes collapse only with
matching multiplicity in the weak stream. Other duplicate checks remain.
No addends, weak lookup ordinals, threaded binds or non-weak definition
markers in the weak stream. This is experimental planning only.

LLVM reports 42 weak writes in four fresh Darling libraries, including nine
repeated slots in libc++.1. Four other images have the flag and no weak
writes. Both full stores stop while parsing libquarantine's export trie,
before applying overlays. This measurement does not establish guest support.

### Export aliases and prefix terminals

`tplan --aliases` / `plan_with_aliases` extends the weak profile. A branching
nonterminal with a nonempty name may use its last edge to encode the prefix
itself. Only a terminal child is accepted on that empty edge. Name uniqueness,
node, offset and depth checks still apply. Explicit export aliases use their
own 1-based dependency ordinal and optional renamed import. The target must
resolve to a direct export, possibly through whole-dylib edges. Reject alias
chains, self resolution, conflicting flags and missing providers.

The fresh 43-file echo inventory contains 385 empty edges across 28 images
and 134 aliases (22 in libsystem_c and 112 in libxpc). With the interpreter
kept separate and 16 MiB slide spacing, echo stops at duplicate_fixup
0x20000c000. LLVM lists both a rebase and lazy bind for that slot. The jq
store stops at unresolved_symbol for _open. Neither reaches guest entry.

### Lazy pointer pairs in the aliases profile

A classic lazy pointer slot may have a rebase to a file-backed executable
__TEXT,__stub_helper and a second, ordinary or lazy, resolved bind. Keep
only the final eager value for an aligned S_LAZY_SYMBOL_POINTERS slot.
Reject unresolved weak imports, nonzero addends and unrelated duplicate writes.
The strict, re-export, upward and weak profiles keep their existing behavior.

The aliases profile accepts a zero-size ordinary binding stream in a dylib
after checking its file offset. It also accepts a final decoded DO_BIND
(0x90) at the exact end of an eight-byte-sized stream. The latter occurs in
libsystem_c, libmacho, libxpc and the 112-byte ordinary bind stream of
/bin/ls in the fresh arm64 build. Executables still require a nonempty
ordinary stream. Weak streams and incomplete operands remain excluded. A resolved weak import is eligible for lazy-pointer pairing only
with its actual provider. An unresolved weak import still fails the pair.

In the aliases profile, two-level dylibs with classic rebases or
DYLD_CHAINED_PTR_64 rebases can mark a non-unique C++ RTTI name with
bit 63. For chains, only high8 0x80 in format 2 is eligible here.
The offset format remains limited to the executable data rules below.
The preceding word must bind a class,
single-inheritance or multiple-inheritance typeinfo vtable in
/usr/lib/libc++abi.dylib with addend 16. The two words must lie together
in __DATA_CONST,__const or __DATA,__const_weak. The low address must
point into a read-only __TEXT,__const name of 1–1024 ASCII letters,
digits or underscores followed by NUL. The planner checks the slide on
the low address before restoring bit 63. Consumers must recompute the
exact plan before accepting a marked rebase and preserve the full word
on write. This does not authorize tagged pointers in general.

The aliases profile accepts eager descriptor imports in two-level dylibs.
Every slot of a file-backed, aligned, writable and non-executable
S_THREAD_LOCAL_VARIABLE_POINTERS section requires a nonoptional, zero-addend
bind to a thread-local export. Ordinary exports require a positive ordinal.
A weak descriptor definition is accepted only for a chained weak lookup
(ordinal -3) in the defining dylib with MH_WEAK_DEFINES and MH_BINDS_TO_WEAK.
That definition must be unique across the closure and used by a local slot.
Competing providers, weak imports and duplicate fixups are rejected.
The loader writes the descriptor address. Only the provider registers storage.
The host tests cover classic and chained binds at two slides.

The aliases profile allows a thread-local export in a dylib when
its slid value exactly matches a validated descriptor start. For example,
the fresh ncurses dylib exports __nc_abiver at 0x50000, with a bootstrap
bind and a four-byte template. A normal bind, weak overlay or named
re-export cannot consume a thread-local symbol. The default profile
continues to refuse this export kind.

### Lookup for startup

`plan_with_lookup(store, req, image, symbol)` builds the complete aliases
plan and returns it alongside an optional (provider index, slid VA).
Lookup starts at the exact loaded image path, follows the same ordered
whole-dylib re-exports and checked named aliases as a two-level bind,
and applies no bind addend. An absent image or symbol yields None only
after the full plan succeeds. Absolute exports, thread-local exports and
out-of-range or overflowing virtual addresses fail. The consumer must
verify the returned plan against the loaded plan and check the provider's
actual mapping and permissions for the intended code or data access.

### Chained weak lookup in executables and dylibs

Under `--aliases`, a two-level executable or dylib with MH_BINDS_TO_WEAK and
chained fixups can bind a zero-addend ordinal −3 import to a direct
definition. The first weak definition in load order wins unless there is
one strong definition. Multiple strong definitions, aliases, absolute
symbols, thread-local exports and unmapped targets are refused. Missing
definitions fail unless the import itself is optional. Classic weak
overlays and the strict survey keep their previous behavior.

### Initializer offsets in the aliases profile

A read-only executable segment may contain up to 64 little-endian
32-bit initializer offsets per S_INIT_FUNC_OFFSETS section. The table
must be file backed at the matching segment offset. Each entry is relative
to the slid Mach header and must land on an aligned instruction within
the same image's file-backed executable __TEXT,__text. Dependency order
and table order are preserved. Combining offset and pointer initializer
sections in one image is unsupported. The strict survey still flags the
section type. Planning alone does not demonstrate initializer execution.

### Main executable run paths

In the aliases profile, a main executable can name a dependency with
`@rpath/` and supply LC_RPATH directories in search order. Absolute
directories and main-relative `@executable_path/` and `@loader_path/`
prefixes expand within the guest store. Parent traversal above root is
rejected. The first present image must have the requested install name.
The plan records its absolute store path and preserves the load command
name on the dependency edge. No host search, environment overrides,
symlink handling or inherited dylib run paths are provided here.

### Tagged data in chained executables

The aliases profile accepts high8 0x80 in DYLD_CHAINED_PTR_64_OFFSET
rebases of two-level executables. The planner checks the complete writable
slot and its read-only data target against unique file-backed sections.
It admits two pairs from the pinned Ghostty 1.4.0 arm64 image, 83 references
from __DATA_CONST,__const to __TEXT,__const and 11 from __DATA,__data to
__TEXT,__cstring. It slides the low address and restores bit 63. All
dylib type-name rebases still require their adjacent libc++abi vtable.

The strict survey continues to report chained_high8. The loader test in
runtime/linker/fixtures/tagged.py generates both pairs plus malformed cases.
These checks cover pointer representation only. They do not resolve the
application's framework dependencies or establish startup.

### Dylib initialization routines

In the aliases profile, a dylib may have one 72-byte LC_ROUTINES_64 command
with a zero module index and zero reserved words. The initializer is a
preferred virtual address. After adding the slide it must identify an
aligned instruction in file-backed, executable, non-writable __TEXT,__text.
A routine makes its dependency cycle ineligible for the inert-cycle rule.
The planner schedules it after dependencies and before the same dylib's
section constructors. The strict profile still reports load_command 0x1a.

The verified startup test inserts the command into an original fixture
before signing. Its section constructor traps unless the routine ran first.
The two guest layouts test this calling order independently of the Darling
CoreFoundation framework that motivated the change.
