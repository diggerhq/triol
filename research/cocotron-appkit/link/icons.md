# Classic icon calls from MacWorkspace

After the [AppKit baseline](README.md), use the same LLVM 21.1.8 tools,
Darling 2e20fd3d checkout and its pinned libcxx submodule in scratch.

```sh
git -C "$scratch/src/darling" submodule update --init --depth 1 src/external/libcxx
python3 -IB link/icons.py "$scratch/src" "$scratch/work" "$scratch/icons"
```

The full AppKit link with CoreData stopped at ReleaseIconRef. In isolation
the MacWorkspace object imports five calls for the classic icon path. This
probe builds four Darling translation units in scratch (GPL, see individual
notices, plus libcxx headers at bdf7aa12). It limits the public surfaces to
the five calls and two helpers. No upstream code or binaries are stored here.

| Subset | AppKit imports | Other bindings | Flat imports |
| --- | --- | --- | ---: |
| CarbonCore edb49875 | DisposeHandle, GetHandleSize | supplies NewHandle | 22 |
| LaunchServices d99170cb | ReleaseIconRef, GetIconRefFromIconFamilyPtr | supplies _LSIconRefCopyContent | 11 |
| HIServices dc173314 | IconRefToIconFamily | uses both helpers | 52 |

Dropping LaunchServices from the HIServices inputs adds a flat import
and fails the residual check. AppKit 2a6f68f9 keeps 5,444 direct exports,
40 UIFoundation bindings and 1,055 flat imports. These are isolated
baseline counts. Each subset writes shell-quoted linker arguments to
its .inputs file for an independent link. Replace diagnostic dependencies
with strict builds before testing dependent links.

All images use dynamic lookup after confirming strict failure. Do not
stage them in a guest. This tests symbol resolution only. MacWorkspace
also looks up an optional classic data reader at runtime. No reader,
icon conversion or visible icon was tested.

## File types and default handlers

After adding the icon providers, the combined link first stopped at
`_kUTTypeDiskImage` in `-[MacWorkspace iconForFileType:]`. To include
Darling's constants.c, LSInfo.m and UTType.m, initialize the header
dependencies alongside libcxx and use a fresh output directory.

```sh
git -C "$scratch/src/darling" submodule update --init --depth 1 src/external/fmdb src/external/sqlite
python3 -IB link/icons.py --types "$scratch/src" "$scratch/work" "$scratch/types"
```

The script checks Darling's gitlinks for FMDB (06ccf5a9, see its LICENSE)
and SQLite (bff9af06, public domain). Only headers are used from these
two projects. LaunchServices 26a157f3 exports 26 names. AppKit 652d8df9
binds 11 additional constants, seven LS functions and five UTType
functions, preserving 5,444 exports and leaving 1,032 flat imports in
this isolated link. Removing `_kUTTypeDiskImage` from the provider's
export list fails the AppKit residual check.

LaunchServices itself has 81 strong flat imports and two weak CFURL
package hooks. It still needs FMDatabaseQueue, FSGetCatalogInfo,
FSPathMakeRef, _LSIsClassicApplicationURL and _LSWaitForRegistrations,
among others. The code expects /private/var/db/launchservices.db.
No database access or file association behavior was tested. The same
host-only restriction applies.

## URL launch and registration

With the file types included, the combined AppKit link first failed on
LSOpenFromURLSpec in MacWorkspace. To include the launch calls, follow
the file type setup above and add the pinned logging headers.

```sh
git -C "$scratch/src/darling" submodule update --init --depth 1 src/external/libtrace
python3 -IB link/icons.py --open "$scratch/src" "$scratch/work" "$scratch/open"
```

This mode includes --types. It uses the Darling libtrace headers at
ab7592a9 and compiles LaunchServices.c, LaunchServices.cpp, LSClassic.c
and LSOpen.m. The C++ source needs ICU's C++ API and C++17. The five
additional exports are LSOpenFromURLSpec, _LSOpenFromURLSpecWithInitialEvent,
LSOpenURLsWithRole, LSOpenApplication and LSRegisterURL. Removing
LSOpenFromURLSpec from the export list fails the AppKit residual check.

In isolation AppKit 36a0201d retains 5,444 exports with 1,027 flat
imports. LaunchServices 0ef1e074 has 31 exports and 218 flat imports
including two weak package hooks. It still needs file manager calls,
database access and service communication. The host-open helpers remain
unresolved. No host bridge is built or invoked. These diagnostic images
must stay outside the guest. No file opening or registration was tested.

## File references and forks

Use the same inputs as --open with a fresh output directory.

```sh
python3 -IB link/icons.py --files "$scratch/src" "$scratch/work" "$scratch/files"
```

This includes --open and adds Darling CarbonCore's FileManager.cpp and
Files.cpp. AppKit 79dc7d93 binds FSRefMakePath from MacWorkspace and
retains 5,444 exports with 1,026 flat imports. LaunchServices adabb6c3
binds both C and C++ forms of FSRefMakePath, FSPathMakeRef, FSGetCatalogInfo and five
fork calls. Its isolated flat count falls from 218 to 209. Removing
CarbonCore from its link fails the LaunchServices residual check.

CarbonCore b0d5d3c4 itself has 81 flat imports. Among them are
sys_handle_to_name, sys_name_to_handle, CloseResFile and ResError.
This host diagnostic does not provide Darling's file handle backend.
No path conversion or fork I/O was run. Keep all images out of the guest.

## LaunchServices database queue

Use the same pinned submodules as --files. This mode also compiles
FMDatabase, FMDatabaseAdditions, FMDatabaseQueue and FMResultSet from
Darling's FMDB checkout (06ccf5a9, MIT, see LICENSE) in scratch.
The pool is outside this subset. No upstream code or images are stored here.

```sh
python3 -IB link/icons.py --fmdb "$scratch/src" "$scratch/work" "$scratch/db"
```

FMDB 374d6553 exposes only the queue class. It has 114 required flat
imports including 58 SQLite symbols. Use FMDB.inputs for independent
linking with SQLite, Foundation, objc and System. LaunchServices d45d0201
keeps all nine CarbonCore bindings and now binds the queue at ordinal 2,
leaving 208 flat imports. Dropping the FMDB input fails the residual
check. AppKit 79dc7d93 stays byte-identical because it has no direct
dependency on FMDB. This tests host linking only. It does not exercise
the database, dispatch queue execution or file associations. Do not load
any diagnostic image into the guest.

## Registered handlers only

With the same pins as --fmdb, run

```sh
python3 -IB link/icons.py --local-handlers "$scratch/src" "$scratch/work" "$scratch/local"
```

Darling's URL dispatcher uses the host desktop for selected schemes and
folders without a handler. In scratch, this mode removes those branches.
Explicit application launches keep their existing path. Other URLs and
folders use the existing registered handler lookup, which retries after
registration and reports kLSApplicationNotFoundErr for missing handlers.
The unused XDG helper namespace also goes away to avoid initializing
two command paths. Both source edits require exact input hashes.

LaunchServices fa69ddce keeps 31 exports and 204 flat imports. Relative to
--fmdb only the three host helpers and the C++ initializer's ___cxa_atexit
disappear. Reverting the source edits fails the host import check.
For a combined link replace LaunchServices.c.o and LaunchServices.cpp.o
together. AppKit's separate weak MacWorkspace reference remains in this
isolated probe. This checks ARM64 linkage only. Registration, launchservicesd
and event delivery have not run here. Keep diagnostic images out of guests.

## Read-only CoreTypes registry probe

The signed Swift UTType probe reported SQLite 14 (SQLITE_CANTOPEN).
Darling LSInfo.m opens /private/var/db/launchservices.db read-only.
To isolate the registry data from guest file access, use Python 3.11+
with SQLite serialization and a fresh scratch output path.

```sh
python3 -IB link/coretypes_registry.py "$scratch/src/darling" "$scratch/launchservices.db"
```

The original helper checks both input hashes before executing SQL. It uses
Darling 2e20fd3d CoreTypes/Info.plist and launchservicesd/schema.sql
(repository LICENSE GPLv3, neither input carries a separate license notice).
Keep inputs and derived data in scratch. No distribution decision is implied.

The empty schema fails the positive checks. Importing all 154 declarations
preserves parent and tag order. The host read-only reopen checks plain text,
transitive data conformance, extension and MIME lookups, preferred MIME,
an unknown extension and SQLite integrity. Existing files are refused.
This is a version 3 type registry only. It omits bundle ownership, daemon
migrations and app registration. The check does not mount a guest file,
exercise FMDB or establish UTType behavior on ARM64.
