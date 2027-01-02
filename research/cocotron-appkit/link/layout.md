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
The check pins both strict images, their exports and their import ordinals.
CollectionViewCore binds all 17 external names directly. CoreAutoLayout
binds 70 directly, retains the 312 local weak lookups and uses weak lookup
for the C++ operators __Znwm and __ZdlPvm. These are required imports.
Neither library has a flat lookup. No guest installation or layout execution.

## Foundation initialization order

Append `--upward` to the SDK command to test the dependency direction
specified by the pinned CoreAutoLayout CMakeLists.txt. LLD 21 reports
`-upward_library` as unimplemented. The probe links a separate unsigned
CoreAutoLayout and changes the kind of the first dependency, Foundation,
to LC_LOAD_UPWARD_DYLIB. It checks both unsigned variants against the
original strict exports and chained imports. The signed output stays intact.

In the upward planner, this orders CoreAutoLayout before Foundation while
retaining Foundation as the provider at ordinal one. The ordinary load
would require the opposite order. These are host comparisons only. They
do not establish a valid order for the rest of the graph or test that
initializers execute successfully. Do not stage the diagnostic outputs.

For a direct linker check, pass `--ld64 PATH` with the SDK command.
Use I02's `build/src/external/cctools-port/cctools/ld64/src/aarch64-apple-darwin20-ld`.
This builds two additional unsigned images from the same eight objects.
The second link passes `-upward_library` for Foundation. No edits are
made to either file. The test requires identical bytes apart from that
load command, the same exports as the strict LLD image and the same 73
undefined symbol rows from `llvm-nm -um`. These rows include provider
names and are distinct from the chained binding records checked above.
