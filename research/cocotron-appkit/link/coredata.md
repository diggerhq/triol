# CoreData classes requested by AppKit

The first strict failure after adding Objective-C, Foundation, CoreFoundation
and libSystem to the [graphics relink](appkit.md) was the managed object
context class in NSPersistentDocument. Test the five class references
separately using the [414-object baseline](README.md) and LLVM 21.1.8.

```sh
git -C "$scratch/src/darling" submodule update --init --depth 1 src/external/sqlite
python3 -IB link/coredata.py "$scratch/src" "$scratch/work" "$scratch/cd" --jobs 8
```

The build uses 46 of 48 Objective-C units from the pinned Cocotron source
lists. It excludes NSCoreDataPrivateClasses.m (empty private classes) and
NSPersistenceUtilities.m (stub forwarding). It does not build a Swift
overlay. Some methods in the remaining classes are unimplemented.

The diagnostic CoreData image exports 600 names and requests 216, including
39 SQLite calls. Both default strict attempts must fail on undefined symbols.
To require a strict CoreData provider, use a fresh output directory and
append `--sdk "$sdk"` with the I02 runtime tree.

The baseline AppKit relink retains 5,444 direct exports and 40 UIFoundation
bindings. It binds NSEntityDescription, NSFetchRequest, NSManagedObjectContext,
NSManagedObjectModel and NSPersistentStoreCoordinator at ordinal two. Its
1,055 remaining flat imports include the weak Launch Services reference.
This count uses the baseline without the graphics providers.

All images stay on the host. The probe tests neither persistence behavior
nor application startup.
