# U05 · AppKit tables

[Ticket U05](../../../first-wave/next/U05.md) claimed on `worker/U05` at
`a0d10b93`. The first slice targets vertical scrolling, visible row delivery,
sorting and editing in a 10,000-row table. U01 and U03 are absent at this
base. Keep substitutes in tests only. Guest and reference evidence pending.

## Host replay

Run `frameworks/AppKit/tables/check.sh` from the root with Clang, Python 3
and GNU libobjc (Debian trixie packages clang, python3, libobjc-14-dev).
Set OBJC_LIB to the absolute shared library path if there is no -lobjc link.
The script also cross-compiles Tables.m to an arm64 Mach-O object against
test declarations. Neither build needs an SDK. Expected stdout follows.

```
host rows=10000 pages=2000 edit=3210 id=6789 OK
data mismatch row=0 expected=9999 actual=9998
host unsupported u05_edit
```

The replay enumerates half-open visible ranges, requests each cell and
view, and compares identity with an arithmetic oracle. The source owns
sorting, calls reloadData, and persists edits. The mutant rotates the
sorted array one position. Its exit 2 and the invalid edit's exit 77 are
required, along with the specific diagnostics.

## Integration boundary

Manual reference counting, UI thread only. Keep the source and delegate
alive while installed. Use a flipped, zero-origin document as the clip's
sole subview. Use one column with an explicit prototype cell, uniform
heights of 1–65536 points, up to 1,000,000 rows. The cell is reused on
the next request. Delegate views are returned directly without caching.
The local thumb rectangle and edit commit hook still need painting,
input and field editor integration. There is no outline, collection,
split or tab implementation here.

Without test include paths, `clang -fsyntax-only Tables.m` first fails on
AppKit/NSControl.h. U03/U01 headers, Foundation and a nonreturning guest
TirolTablesUnsupported adapter are needed. Tests supply a GNU-runtime
root object, view hierarchy, control, cell, immutable descriptor token
and diagnostic exit only. Never include tests in the guest. Missing
selectors still need the runtime's unsupported dispatch path.

Original Apache-2.0 code and synthetic data based on U05, docs/contracts.md
and public AppKit selector conventions. No external source, SDK, art or
reference capture imported. GNU libobjc is a host test dependency only.
