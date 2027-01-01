# F01 host-model captures

Reference Mac: Limrun macOS VM via the thread's device tool (started, captured, stopped; no `lim ... create`).
macOS 27.2.1 (26B131), Darwin 27.2.0 `xnu-13432.41.4~25/RELEASE_ARM64_VMAPPLE` arm64, `/usr/bin/python3` 3.9.6.
Case directory under `/tmp` (`/private/tmp`, Data volume, APFS; case-insensitive, as the lookups show).

```
lim macos exec --no-create -- sh -c 'cd f01 && for i in 1 2 3; do /usr/bin/python3 -I host_model.py ops.txt > mac$i.out 2>&1; done; cmp mac1.out mac2.out && cmp mac1.out mac3.out && echo SAME3; shasum -a 256 host_model.py ops.txt mac1.out'
SAME3
bd55b1bfbd2935186e8135147f06b73d7873664c82532bdab5322bf3a43ffebf  host_model.py
f9f4a0489e9b9f1a1f2415cba0a3ef1f220c072cd6c9da333bd355a01e5c477d  ops.txt
30a4321c8bba66cf0675292f089f3ac91ffd938fd24e57a29a5d1c2f5de5d883  mac1.out
```

`mac1.out` is committed byte for byte as `vectors/darwin.out` (our own probe's observed results; A11 text policy).
`vectors/linux.out` is the same model on the Linux builder (Ubuntu 24.04, kernel 7.0.0-1017-azure, ext4 or overlay, Python 3.12.3),
kept only to show where a Linux host model would have been wrong for Darwin.
