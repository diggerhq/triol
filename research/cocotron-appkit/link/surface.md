# CPU-only IOSurface link experiment

Use the pinned AppKit source tree, verified Ghostty ARM64 slice and unwrapped
LLVM 21.1.8. Run from research/cocotron-appkit.

    python3 -IB link/surface.py SRC THIN FRESH

This compiles Darling's IOSurface api.m and constants.m (GPL-3.0-or-later)
in scratch with a separate local Objective-C implementation. The 47-name
export list includes all ten strong Ghostty imports at ordinal 18.
The diagnostic leaves 29 imports for the system libraries. For a separate
strict check use api.m.o, constants.m.o and surface.m.o in order, with
-dead_strip and -exported_symbols_list IOSurface.api. No guest installation.

For packed CPU storage, width, height and bytes per
element are required. Row stride, allocation size and pixel format are
optional. The display stream can also supply two explicit planes for
420v or 420f with an allocation size. Plane zero stores luma and plane
one stores interleaved chroma at half resolution rounded up. Each plane
requires width, height, bytes per element, stride, offset and size.
Packed surfaces report zero explicit planes and allow queries at index zero.
Bi-planar surfaces report two. Width and height count samples, independent
of row padding. A chroma sample takes two bytes. Invalid indices return
zero for width, height and bytes per element.

The five private Metal entry points use the pinned Darling
IOSurfacePriv.h callback interface for local surfaces. Heap allocations
have no DMA-BUF or remote holders, so export and sharing queries return
false. Metal must use a texture copy. Up to four clients can register.
A lock calls writeback outside the registry and surface monitors. Its
owning thread can acquire a nested lock to update pixels. Other callers
get kIOReturnCannotLock until synchronization ends. A normal sync consumes
the observed report even if the client discarded its texture and skips
writeback. A newer report survives a read lock. A CPU write lock advances
the seed on acquisition and its unlock clears pending reports. Direct
memory writes and purging also clear pending reports. Outside callbacks,
avoid-sync locks reject pending copies and otherwise use finish for
version 2 clients. The new
import is pthread_self for identifying recursive calls.

Overlapping or out-of-range storage and other keys are rejected. The surface supports exclusive CPU locks,
write seeds, use counts, attachments and explicit purging. There is no
automatic memory-pressure reclamation. Remote creation returns a null port
and remote lookup returns nil. This backend never submits GPU writes.
It cannot share pixels with a window server or present a Metal drawable.

Add `--graphics GRAPHICS` with the original graphics probe directory to
relink its 79 objects with IOSurface alone. This checks all 27 IOSurface
bindings, including the 13 additional display stream symbols. The
alignment helper uses the pinned CPU path with DMA-BUF unavailable.

The offline suite runs the C storage code natively, including overflow,
padding, invalid unlock, read-only access and purge controls. It also checks
callback order, duplicate rejection, seed changes and pending writes. Objective-C
dispatch, client calls and ARM64 execution are untested.
