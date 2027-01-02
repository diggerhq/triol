# NSNib and the UIFoundation decoder

Run after the [host baseline](README.md) with the same pinned checkouts
and LLVM 21.1.8. Use a new scratch output directory.

```sh
python3 -IB link/nib.py "$scratch/src" "$scratch/work" "$scratch/nib"
```

The baseline omits NSNib.m because Clang defines IBOutlet, leaving NIBDEBUG
undeclared. The upstream DARLING guard supplies the logging macro. Removing
`-DDARLING` reproduces the compile failure. The existing 414 objects and
committed baseline measurements are unchanged.

This probe uses darling-cocotron NSNib and Darling 2e20fd3d UIFoundation
sources in scratch only (see individual license notices). From the pinned
UIFoundation.m it keeps the notices, includes, two archive constants and
the archive signature check. It checks the exact compiled definitions.
No placeholder functions or environment initializer from that file enter
the link. Decoder.inputs lists the two decoder objects without text keys.

UIFoundation d528bb2d exposes 102 symbols and has 43 flat imports. AppKit
6164c308 keeps its previous exports and now defines NSNib, NSNibOwner and
NSNibTopLevelObjects. UINibDecoder and UIDataLooksLikeNibArchive bind to
UIFoundation. NSFormatter and kCFBundleNameKey add two unresolved names,
leaving 1,059 flat imports in this isolated build. Omitting the signature
check breaks the definition and binding checks.

Both images use diagnostic dynamic lookup after strict failure. No archive
was decoded, no guest code ran and these images must stay out of the guest.
For a combined link, add NSNib.m.o to AppKit.inputs and Archive.m.o to the
48-unit UIFoundation object set. It already includes UINibDecoder.m.o.
Both builds exclude UINibCoderValue and UINibStringIDTable, which forward
to placeholder methods. Neither is needed for the measured bindings.
