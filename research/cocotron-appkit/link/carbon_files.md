# File Manager helpers in the ARM64 CarbonCore probe

Use the same scratch checkout as [the resource link](apple_events.md)
and the output of [icons.py --files](icons.md). Fetch the volume metadata
header at the gitlink recorded in Darling.

    git -C SRC/darling submodule update --init --depth 1 -- src/external/darling-dmg
    python3 -IB link/carbon_files.py SRC ICONS_OUTPUT FRESH_DIRECTORY

The original eleven objects export the union of 31 names required by the
icon, event, resource, region and pasteboard probes. The two memory objects
come from the icon build. Three more objects keep the export list unchanged.
Omitting each restores a distinct group of unresolved calls.

* FileManagerHFS.cpp supplies seven name, sidecar and fork helpers.
* FileManagerVolumes.cpp supplies eight volume and drive helpers.
* DateTimeUtils.cpp supplies the UTC conversion.

With no external providers, the list of unresolved imports changes from
141 to 137. The 16 internal calls disappear and 12 external references
appear, including getfsstat, statfs, strncasecmp, strnlen, strrchr, three
CoreFoundation string calls and four C++ string methods. The two Darling
file-handle calls remain in both measurements.

These are diagnostic host links only. No disk access through the ARM64
code, guest staging or distribution. The extra darling-dmg header
(floppy_tracks.h, GPL-3.0-or-later) stays in scratch with the pinned
Darling sources.
