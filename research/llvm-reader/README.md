# LLVM 21 reader sizing probe

This isolated experiment measures a small part of Iridium's dependency on
`/usr/lib/libLLVM-21.dylib`. The client imports 18 LLVM-C symbols. It does
not run passes, provide the rest of Iridium's API, or enumerate a device.

## Reproduce

Use Linux, Python 3.11+, GNU tar, curl, CMake, Ninja, perl, ed, unifdef and
LLVM/Clang/LLD 21.1.8 including native libLLVM, llvm-config, llvm-as,
llvm-tblgen, llvm-ar, llvm-ranlib, llvm-nm and llvm-objdump. Run from here.
Keep everything in a fresh private scratch directory outside Git.

```sh
B=$(mktemp -d)
python3 -IB fetch.py "$B"
JOBS=3 bash build.sh "$B"
python3 -IB link.py "$B" --test-imports
python3 -IB link.py "$B" --measure
```

With Nix use unwrapped clang and clang++ for CC and CXX, with RESOURCE_DIR
set to the output of the wrapped `clang -print-resource-dir`. Leave native
clang on PATH. JOBS accepts 1 through 4. Inspect hdr.log, config.log and
ninja.log in B for build details. fetch.py accepts cached archives named in
archives.sha256 and verifies each before extraction. LLVM and Apple OSS
commits come from runtime/swift/pins.tsv plus Libinfo and copyfile in fetch.py.

The existing Swift header builder supplies the public Darwin headers. Add
XNU bsm, Libinfo pwd and copyfile declarations and install pinned libc++
headers. The incomplete Mach MIG umbrella precludes LLVM's Darwin assumption
that mach/mach.h works. The generated config selects LLVM's conditional
fallback for Process and Signals, with crash overrides disabled. No LLVM
sources are modified. objects.txt selects 157 CMake object targets extracted
by LLD for the rooted client APIs, so unrelated platform and codegen sources
are outside the build. All selected targets must compile.

The same C client runs natively against LLVM 21.1.8 and compiles for Darwin
arm64 macOS 14. It checks the exact version, parses generated bitcode, reads
the return constant, distinguishes 42 from 43, requires diagnostics for
truncation and invalid magic, disposes resources and repeats. Success is 37.
Only the native control has executed here.

## SDK owner replay

Compare the raw, underscore-prefixed Mach-O names against a sorted inventory
union (one name per line). This checks spelling only. Provider ordinals and
reexports require the actual strict link.

```sh
LC_ALL=C sort -u "$UNION" >"$B/union.txt"
LC_ALL=C comm -23 undefined.txt "$B/union.txt"
python3 -IB link.py "$B" --sdk "$SDK"
```

Use a trusted guest dylib tree with no text stubs, including usr/lib/
libc++.1.dylib, libc++abi.dylib, libSystem.B.dylib and their reexports.
The script checks the three direct inputs for thin ARM64, install names and
signature commands. Signature verification remains the guest planner's job.
Both modes first require exact strict omission failures for exports.txt
(client without reader) and undefined.txt (reader without SDK). Strict mode
uses -Z, -ignore_auto_link, -syslibroot and -undefined error. See
`$B/strict/provider.log` and sorted `provider.txt` for remaining errors.
The linked strict image must add exactly one import to the 93 object names.
LLD emits a `dyld_stub_binder` GOT binding through libSystem for classic lazy
stubs. The validator checks this in bindings.txt. In sizing mode the same GOT
slot uses flat lookup and llvm-nm lists only the original 93 names.
On success inspect `initializers.txt` for each unslid initializer pointer
resolved through link.map in section order, plus the printed dylib loads,
size, hash, pages and counts. Use a fresh output directory for a new replay.

## Limits

The sizing-only directory uses dynamic lookup for unresolved provider imports.
Never stage either sizing image or its client. The strict client link alone
does not verify the provider. The diagnostic has 93 imports, 18 direct
exports and 117 mapped 16 KiB pages. Its classic fixups avoid the unsupported
chained-link __init_offsets form. With -Oz, assertions, dumps, backtraces and
crash overrides off, ordinary dead stripping shrank 3,453,280 bytes to
1,907,952 bytes. Both images retained 21 initializers. constructors.txt
records their order, including command-line options in PrintPasses and
SafepointIRVerifier and the BuiltinGCs registrations. The probe retains all
of them. Adding 21 to the measured 57 exceeds the 64-entry handoff.
The diagnostic excludes dependencies and store overhead. Measure the actual
strict graph separately before considering a guest run.
