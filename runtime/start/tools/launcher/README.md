# C05 launcher profile

Stack on #871. Fetch the source of #872 once with
`git fetch origin refs/pull/872/head`. From runtime/start, use a private
output directory and the existing signed C05 tools/run.py output BASE
(libSystem.B.dylib and dyld in BASE/build, target/debug/tstart built).

    out=$(mktemp -d)
    mkdir "$out/off"
    C05_DISPLAY_CHILD=1 sh harness/build.sh "$out/off"
    C05_DISPLAY_CHILD=1 python3 -IB tools/launcher/build.py "$out/child"
    C05_DISPLAY_INPUT=1 python3 -IB tools/launcher/build.py "$out/live"
    python3 -IB tools/launcher/check.py "$BASE" "$out/child" "$out/off" "$out/live"

build.py assembles the harness and the pinned production X03 library in
scratch. Cargo resolves local paths offline. No X01 test adapter. The
existing display profile, its syscall restrictions and the single Wayland
session are unchanged. Requires QEMU virt ramfb. Child mode excludes CPU frames.

Each control connection to /tmp/tirol-launcher carries one little-endian
12-byte request and one 52-byte response. See launcher.h. Two connections
can be in progress, with no concurrent execution. The display applies a
complete request before acknowledging it. A disconnected writer cannot
assume rollback. Incomplete commands are discarded on EOF. This is a
trusted single-session diagnostic with no access control or persistence.

The signed parent draws an X01 client, tests partial commands, hides the
rail and forks. The child closes the inherited Wayland descriptor, reads
the changed area through its own streams, reveals and leaves the overlay
and restores pinning. The resumed parent checks the generation and area.
Separate interactive boots capture five QMP frames before exit via the
serial handshake. Guest motion and hit tests use physical coordinates.
This checks policy, not hardware pointer input or launching X03 apps.

## SDK replay

Use C05_LAUNCHER=1 with frameworks/ApplicationServices/guest/build.sh,
or compile core_dock.c with the same flags as key.c, adding the object
and three CoreDock exports to the retained umbrella. For tirol_display.m
and the generated CGS.m add -DTIROL_LAUNCHER and -I pointing to this
directory. At scale 2, AppKit starts at (32,0,368,286) points and CGS at
(32,14,368,286). Auto-hide expands both to x=0 and width=400. The top
menu always occupies 14 points. Re-query on every screen getter.

Link these options only with the matching launcher kernel. The transport
reports errors, including no service and missing scanout. The three private
APIs have no error channel and trap on failed requests. No fallback state.
The strict ARM64 link compares the actual ApplicationServices builds. The
freestanding signed test links the provider directly because its minimal
libSystem fixture has no CoreFoundation. The Objective-C adapters and full
SDK graph require separate replay.

Interface facts only from Ghostty 83fb9562 macos/Sources/Helpers/Private/Dock.swift
and asmagill/hammerspoon_asm.undocumented 85ab33aa coredock/coredock.h
(left 3, start 1), both MIT. Original Codex integration. Uses this repo's
X03 21bdb75e, display_child.c trap convention, X01, and V01 Canvas.

## Standalone signed CPU display

Combine this change on #881 with #878 (9fa68f44) and #877 (124ceba9).
Keep #872 at 21bdb75e available to git archive. From runtime/start, BASE
is the ordinary tools/run.py output including build/libsystem.o. Use a
clean environment with no child, disk or serial-stdin flags.

```sh
cargo build --release --locked --bin tstart
out=$(mktemp -d)
mkdir "$out/off"
C05_DISPLAY=1 C05_DISPLAY_INPUT=1 C05_WORKER=1 C05_CPU_FRAMES=1 \
    sh harness/build.sh "$out/off"
C05_DISPLAY_INPUT=1 C05_WORKER=1 C05_CPU_FRAMES=1 \
    python3 -IB tools/launcher/build.py "$out/live"
TSTART="$PWD/target/release/tstart" python3 -IB tools/launcher/check.py \
    --cpu "$BASE" "$out/off" "$out/live"
```

The live kernel uses the same launcher socket and X03 implementation as
the ordinary display. Use the signed host flags `--aliases --verify-signatures
--large-store --cpu-frames`, descriptor at 0x47f00000, full 544 MiB RAM
file at 0x48000000, QEMU virt with one CPU, 672 MiB RAM and -device ramfb.
No catalog or child. The test checks absent scanout (79), absent service
(78), and grows only signed fixture libSystem zero-fill to exercise live
redraw at 34,816 frames (37) and host rejection at 34,817. Both layouts
check all five captured frames. The signed client uses the same provider
source as the strict ApplicationServices link above. No SDK rebuild or
application launch is part of this test.
