# DiskArbitration references in AppKit

The combined Apple Events host experiment reached
`DASessionUnscheduleFromRunLoop`. Isolate this dependency against the
[414-object baseline](README.md) with LLVM 21.1.8.

```sh
python3 -IB link/disk.py "$scratch/src" "$scratch/work" "$scratch/disk"
```

Compile the five client units from the pinned Darling tree under
`src/frameworks/DiskArbitration` in scratch only. DAClient.c and
DASessionEvents.c carry GPL-3.0-or-later notices. The upstream README
calls the framework a dummy. The ARM64 client has XPC and run-loop
dependencies that its PowerPC fallback omits. Check for these before
accepting the import inventory.

The diagnostic client (83923173) exports 92 names and needs 110 imports,
including 32 XPC names. DiskArbitration.inputs lists the objects for
independent linking. AppKit (6c22f48d) retains its 5,444 direct exports,
binds 13 calls and two keys at ordinal 2, and has 1,045 flat imports.
Omitting the client from the AppKit link must fail verification.

Keep all diagnostic images on the host. This check does not build or
run the daemon, contact XPC, access disks or verify callbacks.
