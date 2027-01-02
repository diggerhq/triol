# N01-3-4 · Objective-C export grade

[Ticket](../../first-wave/next/N01-3-4.md) claimed on `worker/N01-3-4`.
**R01 fails the required ABI surface.** Its 425 exports cover 228 of 230
required rows. The [per-symbol grade](grade.tsv) has no wrong kinds.

| N01-3 tier | Present | Absent | Wrong kind |
|---|---:|---:|---:|
| Public | 138 | 0 | 0 |
| ABI | 90 | 2 | 0 |
| SPI imported by Foundation | 19 | 0 | 0 |
| Other SPI | 67 | 2 | 0 |

The missing ABI pair is `_OBJC_CLASS_$_Object` and
`_OBJC_METACLASS_$_Object`. Both appear as non-external in
`llvm-nm -m libobjc.A.dylib`. [object.s](object.s) links against N01-3's
stand-in and fails directly against R01 on exactly those two names.
The other omissions, `__objc_load_image` and `__objc_map_images`, are
informational. SPI demand is the pool's undefined names minus definitions
across all four parts, as in N01-3.

The [consumer link](link.json) succeeds in relaxed mode. The 457 compiled
objects (517 attempted) reproduce the pinned symbol table. The archive
uses 259 Foundation objects. Strict linking still leaves the same 58
non-objc names, checked byte for byte before accepting the relaxed result.
NSObject, objc_alloc_init and objc_msgSend bind to libobjc. The program
was never run. This says nothing about runtime behavior or guest readiness.

## Reproduce

Use Debian trixie x86-64 with git, ca-certificates, python3, clang, llvm,
lld and libc++-19-dev (tested Python 3.13.5 and Debian LLVM 19.1.7).
From the repository root with network access run

```sh
qa/objc-surface/check.sh
qa/objc-surface/check.sh --link
```

The first command compares the pinned grade and tests both the removal
of _objc_msgSend and a func-to-data change to its expected kind. Each
must add exactly one failure. A successful replay preserves the recorded
FAIL. The second command also fetches N01's sources (~1.7 GB), rebuilds
the consumer and compares link.json including both linker deletion tests.

To grade a different build, put LLVM 19 on PATH and run

```sh
python3 -I qa/objc-surface/grade.py libobjc.A.dylib path/to/N01-3/results > grade.tsv
```

Exit 1 means a public or ABI absence or kind mismatch (see stderr).
The input is a thin arm64 R01-style dylib. A plain TBD loses function
versus data information. LLVM reads the export trie and section ranges.
TEXT entries are functions, class and metaclass labels in __objc_data
are classes, and remaining storage and absolute constants are data.
Unsupported trie flags and ambiguous addresses stop the check.

## Inputs and scope

[check.sh](check.sh) archives exact commits in scratch. R01 b396f81331
builds the dylib with its own tools/build.py, fetching hash-checked headers.
N01-3 7c17daec46 supplies the inventory, demand, consumer, fixtures and
unchanged tools/link.py. N01 afc9315a09 supplies its pinned fetch and
compile tools. The link uses only the real trie names in a flat TBD,
cross-checked against R01 exports.txt. CoreFoundation, CFNetwork,
CoreAutoLayout and libSystem remain N01-3 test TBDs. The old libobjc TBD
is used only for the isolated Object probe.

Original Apache-2.0 harness and probe. The TSV and JSON are generated
observations from the above project inputs. Upstream terms remain as
documented by R01 and N01. No upstream sources or binaries added.
