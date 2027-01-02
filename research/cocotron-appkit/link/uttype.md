# UniformTypeIdentifiers in MacWorkspace

After DiskArbitration the combined host link first needed the UTType
class. Reuse the [baseline](README.md) and the [LaunchServices type
objects](icons.md) with LLVM 21.1.8.

```sh
python3 -IB link/icons.py --types "$scratch/src" "$scratch/work" "$scratch/types"
python3 -IB link/uttype.py "$scratch/src" "$scratch/work" "$scratch/types" "$scratch/ut"
```

There are two different UTType.m files. The LaunchServices one supplies
the C API alongside constants.c. The UniformTypeIdentifiers one supplies
the Objective-C class and initializes the public type table, including
UTTypeHEIC. Extract only the two public tag strings from its companion
UniformTypeIdentifiers.m in scratch. Compiling the whole companion adds
an unrelated stub logging constructor and getenv. The diagnostic checks
for a single initializer offset and the exact remaining imports. Both
sources come from the pinned Darling tree (GPL-3.0-or-later notices).

LaunchServices 2aa22ad1 has 11 exports and 37 flat lookups including two
weak hooks. UniformTypeIdentifiers d9359f41 binds all 11 and still needs
29 imports. Each .inputs file lists objects and export flags only.
For a combined build, union LaunchServices.api with the existing
LaunchServices exports and include each object once. Link the resulting
provider into UniformTypeIdentifiers. The isolated AppKit fd6c8c20 binds
the class and HEIC key at ordinal 2, leaving 1,058 flat imports.

Keep these images on the host. No constructor ran and no type lookup or
HEIC decoding was tested.
