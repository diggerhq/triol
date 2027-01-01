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

The Rust tests also cover these host cases:

- slide misalignment
- a dylib at slide 0 overlapping `__PAGEZERO`
- image overlap and addresses past 2^47
- a non-PIE executable with a slide
- install name mismatch
- survey output
- truncation and byte flips, which never panic

## Unsupported mechanisms (reported, never approximated)

- **Header:** `cpu_subtype` (other than ARM64_ALL), `file_type`, `header_flags`, `flat_namespace`, `thread_local_variables`, `weak_definition_coalescing`, `encryption_info`, `non_pie_slide`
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
- Code signatures, symtab, dysymtab and other non-linking commands are recorded under `ignored_commands` and not validated.
- Dynamic entry still needs independent user-mode startup; the plan does not define a register convention.
- No Mac or ARM KVM was available, so there is no comparison against native dyld. Every fixture is synthetic; no Apple-built binary was used.

## Sources

The format constants come from the public Mach-O and dyld format as commonly documented. They were
checked only by running LLVM's llvm-objdump (21.1.8) on these fixtures. No Apple or LLVM source was
copied or opened, and there is no dependency. See `PROVENANCE.json`.
