# runtime/plan: A12 dynamic link plan

This crate takes the bytes of an arm64 Mach-O executable and its dylibs, addressed by path in the
guest image store, and produces a **pure link plan**. The plan covers:

- the main image, the dyld path and the LC_MAIN entry pc and stack size
- ordered dependency identities with their ordinals
- a slide per image
- every rebase and bind as a checked `(image, address, value)` action, with the symbol, ordinal, source image, and weak or lazy flags
- initializer order (dependencies first, main last)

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
`aarch64-unknown-none-softfloat` target. Tested with Rust 1.90.0 and LLVM 21.1.8.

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

## Unsupported mechanisms (reported, never approximated)

- **Header:** `cpu_subtype` (other than ARM64_ALL), `file_type`, `header_flags`, `thread_local_variables`, `weak_definition_coalescing`, `encryption_info`, `non_pie_slide`
- **Load commands:** `load_command` (unknown), `lc_unixthread_in_dynamic_profile`, `lc_rpath`, `relative_dylib_path` (@rpath, @loader_path, @executable_path, relative), `reexport_dylib`, `upward_dylib`, `lazy_load_dylib`
- **Fixups:** `mixed_fixup_formats`, `rebase_type`, `bind_type`, `threaded_bind`, `flat_lookup_ordinal`, `weak_lookup_ordinal`, and `chained_fixups_version`, `chained_import_format`, `chained_symbols_format`, `chained_pointer_format`, `chained_multi_start`, `chained_high8`. Supported: DYLD_CHAINED_PTR_64 and 64_OFFSET, import format 1, no high8.
- **Exports:** `export_reexport`, `export_stub_resolver`, `export_flags`
- **Init and term:** `init_func_offsets`, `mod_term_funcs`
- **Graph:** `dependency_cycle`

Hard failures are `malformed`, `missing_dylib`, `not_a_dylib`, `not_an_executable`,
`install_name_mismatch`, `too_many_images`, `unresolved_symbol`, `bad_ordinal`, `fixup_bounds`,
`too_many_fixups`, `duplicate_fixup`, `rebase_target_outside_image`, `bad_slide`, `image_overlap`,
`bad_initializer` and `bad_entry`.

## Limits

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
- No Mac or ARM KVM was available, so there is no comparison against native dyld. Every fixture is synthetic; no Apple-built binary was used.

## Sources

The format constants come from the public Mach-O and dyld format as commonly documented. They were
checked only by running LLVM's llvm-objdump (21.1.8) on these fixtures. No Apple or LLVM source was
copied or opened, and there is no dependency. See `PROVENANCE.json`.
