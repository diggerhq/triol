# Collection layout provider

Run from research/cocotron-appkit using the pinned source tree, the
414-object baseline and a new scratch directory.

```sh
python3 -IB link/flow.py "$src" "$base" "$work"
```

NSCollectionView uses NSCollectionViewFlowLayout for its default layout
and reads its scroll direction. The pinned UIFoundation source contains
three speculative private setter/getter pairs that only store values.
The script checks the source digest, omits lines 326–354 in scratch and
checks the resulting selector strings. Restoring those lines must fail
the private accessor check. A selector string does not prove dispatch or
correct geometry.

The isolated link adds the layout class and metaclass and the flow class
to the baseline's 40 UIFoundation bindings. For the larger build in
appkit.py add only NSCollectionViewFlowLayout.m.o to the existing UI
objects. The other five units are already present. The isolated provider
has 46 unresolved imports including text dependencies. Both diagnostics
stay outside the guest.
