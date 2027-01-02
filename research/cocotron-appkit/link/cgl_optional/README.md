# Optional renderer discovery

This opt-in Clang overlay targets [darling-webkit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1).
It inserts an availability check only at entry to gpuIDForDisplayMask.
PAL::OpenGLLibrary(true) borrows the same dispatch-once handle used by
the required wrappers. It must stay open. Check all three symbols before
allocating renderer info, including the cleanup function. A missing
capability produces WebCore's unknown GPU ID (0). The code preserves the
original screen ID, mask, feature flags, PAL calls and cleanup. It assumes
a stable mapped image. Other GL use remains outside this check.

## Local test

Use Linux, Clang 21.1.8, cc, Python 3 and an absent output directory.
WK points to the WebKit root containing Source. Run from this directory.

```sh
python3 -IB check.py "$WK" "$OUT"
```

The test reads the original and overlaid source through Clang and extracts
the actual renderer function, WTF soft-link macros and PAL renderer wrappers.
It builds ARM64 Mach-O fixture objects and runs the host versions in fresh
processes. Test-only functions simulate lookup, single-thread dispatch and
CGL results. A required assertion exits 80. No framework is installed.

* Absent framework and each individually missing function must hit that
  assertion in stock. All four guarded cases must make zero renderer calls.
* Query failure, software rendering and errors on each of three properties
  check early returns. Every acquired test object is destroyed exactly once.
* Full discovery checks mask 1, renderer index 0, property order, both signed
  halves of ID 0xfedcba9887654321 and one destruction on both versions.

## SDK handoff

For overlay generation alone use a fresh OUT and run
`python3 -IB prepare.py "$WK" "$OUT"`. Keep generated WebKit material local.
Use the original unified 26-nonARC.mm compile command with
`-ivfsoverlay "$OUT/overlay.json"` and fresh object and dependency outputs.
Confirm the resolved source path matches the overlay. Check disassembly
for optional loading and three lookups before the first query. Substitute
only that object at the same index for strict relink. Preserve the original
object and signed baseline. Test on a nonzero display mask with OpenGL
absent. A zero NSScreenNumber skips the call and cannot validate this guard.

The SDK owner's original object showed the mask test at 0x8c70, the call
at 0x8c74 and the renderer function at 0x8e4c. PAL's missing-query branch
reaches a trap at 0xb90. Local fixture results do not establish guest
execution or guard any other framework.
