# Layout reexports

Use the AppKit probe's pinned source tree and unwrapped LLVM 21.1.8.
Initialize the metal and libcxx gitlinks under SRC/darling. Run from
research/cocotron-appkit with a fresh output directory each time.

    python3 -IB link/layout.py SRC BASELINE
    python3 -IB link/layout.py SRC FRESH --sdk SDK

The first command isolates the same eight CoreAutoLayout units and one
CollectionViewCore unit used by appkit.py. It pins both diagnostic images
and checks that CoreAutoLayout defines all 312 names requested through
weak lookup. There are 72 and 17 additional flat imports respectively.

The second command also attempts strict links. Use the source-built I02
root from the [text probe](README.md) with libc++.1.dylib and its reexports
at their install paths. No default library search paths are used.
The check requires the same exports, unchanged local weak lookups and a
positive library ordinal for every formerly flat import. It checks the
load list but does not pin which of those libraries supplies each name.
This does not test layout behavior or install anything in a guest.
