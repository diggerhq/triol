# CPU-only IOSurface link experiment

Use the pinned AppKit source tree, verified Ghostty ARM64 slice and unwrapped
LLVM 21.1.8. Run from research/cocotron-appkit.

    python3 -IB link/surface.py SRC THIN FRESH

This compiles Darling's IOSurface api.m and constants.m (GPL-3.0-or-later)
in scratch with a separate local Objective-C implementation. The 25-name
export list includes all ten strong Ghostty imports at ordinal 18.
The diagnostic leaves 24 imports for the system libraries. For a separate
strict check use api.m.o, constants.m.o and surface.m.o in order, with
-dead_strip and -exported_symbols_list IOSurface.api. No guest installation.

Only single-plane CPU storage is supported. Width, height and bytes per
element are required. Row stride, allocation size and pixel format are
optional. Other keys are rejected. The surface supports exclusive CPU locks,
write seeds, use counts, attachments and explicit purging. There is no
automatic memory-pressure reclamation. Remote creation returns a null port
and remote lookup returns nil. This backend never submits GPU writes.
It cannot share pixels with a window server or present a Metal drawable.

The offline suite runs the C storage code natively, including overflow,
padding, invalid unlock, read-only access and purge controls. Objective-C
dispatch, client calls and ARM64 execution are untested.
