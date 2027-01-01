# runtime/dyld-fixups: L02-1 chained fixups, export tries, bind opcodes

`tirol-dyld-fixups` decodes the dynamic-link metadata of one thin arm64 Mach-O (MH_EXECUTE,
MH_DYLIB or MH_BUNDLE) into a portable **fixup plan (v=0)** for L02, and can apply that plan to a
laid-out image. The crate is `no_std` + `alloc`, `forbid(unsafe_code)`, and has no external crates.

It decodes:

- **`LC_DYLD_CHAINED_FIXUPS`**: fixups version 0; imports formats 1, 2 and 3 (`DYLD_CHAINED_IMPORT`,
  `_ADDEND`, `_ADDEND64`); uncompressed symbols; pointer formats `DYLD_CHAINED_PTR_64` (2) and
  `DYLD_CHAINED_PTR_64_OFFSET` (6), which are all the non-arm64e 64-bit formats a user-space image
  uses. Every chain is walked page by page.
- **`LC_DYLD_EXPORTS_TRIE`** (or the export range of `LC_DYLD_INFO`): regular, thread-local and
  absolute entries, weak definitions, re-exports (with or without a new name), and stub-and-resolver
  entries.
- **Classic opcodes** in `LC_DYLD_INFO[_ONLY]`: rebase stream, bind, weak bind (including
  `BIND_SYMBOL_FLAGS_NON_WEAK_DEFINITION` strong overrides) and lazy bind (which is walked past each
  `DONE`).

Anything else is refused with a named error. Nothing is applied from a partial decode.

## API

```rust
let plan = tirol_dyld_fixups::decode(&file_bytes)?;           // Result<FixupPlan, Error>
tirol_dyld_fixups::apply(&plan, &mut image, slide, &resolved)?; // Result<(), ApplyError>
let json = tirol_dyld_fixups::to_json(&plan);                   // v=0 JSON
```

`Error::name()` is the stable class (`chain_next_out_of_bounds`, `ordinal_out_of_range`, ...).
`apply` takes the image laid out by vm offset from `plan.base` and `resolved[i]` is the address of
`plan.imports[i]` (or `None`). It checks every fixup before the first write, so on error the image
is unchanged. A missing weak import binds 0; a missing strong import is `ApplyError::Unresolved`.

## Plan v=0

| Field | Meaning |
|---|---|
| `filetype`, `base` | file type; vmaddr of the segment that maps file offset 0 |
| `segments`, `dylibs` | load-command order; dylib ordinal n is `dylibs[n-1]` |
| `source` | `none`, `chained` (with `pointer_format`) or `opcodes` |
| `imports` | unique (ordinal, name, weak_import); ordinal is a dylib number or `self`, `main`, `flat`, `weak` |
| `fixups` | `{vmaddr, segment, rebase{target, high8}}` or `{vmaddr, segment, bind{import, addend, class}}`, class `normal`, `lazy` or `weak` |
| `strong_overrides` | names the weak-bind stream marks as non-weak definitions |
| `exports` | trie order; `offset`, `absolute`, `reexport{ordinal, name}` or `stub` and `resolver` |

Rebase targets are unslid vmaddrs for both chained formats (format 6 offsets are converted by adding
`base`). Addends are signed and combine the chained import addend with the pointer's inline addend.
In JSON, addresses are lower-case hex strings and addends are decimal.

## Checks

Every decode check returns an error instead of clamping:

- chain next offsets must stay inside their page and the segment's file bytes;
- reserved bits must be zero;
- bind import indices must be inside the import table;
- every library ordinal (chained import, bind opcode, re-export) must name a loaded dylib or a
  special lookup;
- fixup locations must lie in a writable segment, with room for a pointer;
- rebase targets must fall inside the image's mapped span;
- trie nodes may not be reached twice (no loops or shared nodes);
- arm64e formats, `START_MULTI`, threaded binds and non-pointer fixup types are refused.

Fixed maximums are in `src/lib.rs`: 64 segments, 4095 dylibs, 2^20 imports and exports, 2^22
fixups, and 4096-byte names. Exceeding one gives `too_many`.

## Commands

```sh
runtime/dyld-fixups/check.sh          # fmt, tests, no_std build, corpus build + check.py; exit 0 = pass
runtime/dyld-fixups/check.sh --write  # same, then rewrite vectors/v0.json (review the diff)
cargo test --locked                   # handcrafted images: apply all-or-nothing, named errors, no panics
sh fixtures/build.sh OUT              # clang + ld64.lld corpus, every image linked chained and classic
python3 -I tools/corpus.py OUT        # synthetic trie dylib, 64_OFFSET transcode, negatives
python3 -I check.py OUT target/debug/examples/dump
```

`check.sh` needs Rust 1.85 or later with the `aarch64-unknown-none-softfloat` target, clang,
ld64.lld, llvm-objdump and python3. It was tested with Rust 1.90.0 and LLVM 19.1.7. Build products
go to `target/`.

## Corpus and vector

`fixtures/*.c` are original sources. `build.sh` links a libSystem stand-in, `libprov`, a `libumbrella`
that re-exports it, 17 small libraries, a `user` executable and a `plugin` bundle. Each is linked
twice, with `-fixup_chains` and `-no_fixup_chains`, giving 10 images. Together they cover:

- rebases across several pages;
- positive and negative addends;
- weak imports and weak definitions;
- flat, main-executable and weak-lookup ordinals;
- TLV;
- more than 16 dylibs (import format 2);
- lazy and weak bind streams.

`tools/corpus.py` adds two more positives:

- `synth-trie.dylib`, with the trie entries ld64.lld cannot emit (re-exports, stub-and-resolver,
  absolute);
- `user.chained64off`, a transcode to format 6.

It also writes 8 negatives, each with one corruption.

`check.py` compares every plan record with `llvm-objdump --macho`, in both directions:

- chained images against `--dyld-info`;
- classic images against `--rebase`, `--bind`, `--lazy-bind` and `--weak-bind`, with rebase targets
  read from the file;
- exports against `--exports-trie`.

Each negative must be refused with its named error. `vectors/v0.json` pins each image's sha256,
record counts, a digest of all records and the full bind and export lists. An image whose bytes
differ (another clang or lld build) is reported as `NOTE` and checked against llvm-objdump only.

## Limits

- No Mac is available, so nothing is compared with Apple's `dyld_info` or native dyld. The reference
  is LLVM's llvm-objdump, and the corpus comes from ld64.lld, not ld64.
- Re-export and resolver trie entries come from a synthetic dylib, because ld64.lld cannot emit them.
- Formats not decoded: arm64e (1, 7, 9, 12), 32-bit (3, 4) and kernel-cache (5, 8, 10, 11) pointer
  formats; compressed symbol names; `DYLD_CHAINED_PTR_START_MULTI`; threaded bind opcodes.
- A rebase target must lie inside the image's mapped span, although dyld itself does not require
  this.
- `apply` writes 8-byte little-endian pointers only. It does not resolve symbols, run resolvers or
  handle TLV descriptors; those belong to L02.
