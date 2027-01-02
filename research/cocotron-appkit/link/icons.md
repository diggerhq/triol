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
