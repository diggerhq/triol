# F01 host-model captures

Reference Mac: Limrun macOS VM via the thread's device tool (started, captured, stopped; no `lim ... create`).
macOS 27.2.1 (26B131), Darwin 27.2.0 `xnu-13432.41.4~25/RELEASE_ARM64_VMAPPLE` arm64, `/usr/bin/python3` 3.9.6.
Case directory under `/tmp` (`/private/tmp`, Data volume, APFS; case-insensitive, as the lookups show).

```
lim macos exec --no-create -- sh -c 'cd f01 && for i in 1 2 3; do /usr/bin/python3 -I host_model.py ops.txt > mac$i.out 2>&1; done; cmp mac1.out mac2.out && cmp mac1.out mac3.out && echo SAME3; /usr/bin/python3 -I stat_layout.py; shasum -a 256 host_model.py stat_layout.py ops.txt mac1.out'
SAME3
(stat_layout.py: all 16 fields "ok" at the offsets in src/stat.rs)
tail untouched past 144: yes
layout ok size=144
819bf45e0d4b17a763a24930b954733ee4733cb43d7bdafc3fa931ed55a09816  host_model.py
94f85f819b4ccc16760072260c842eaca3a7db173f92f2a455270724e0ed5445  stat_layout.py
9047f24b3a14a7a45d171fec01e0b55de9ac6b782c574192992da317e7753af2  ops.txt
31483b05b99216d94114c95b571f555af8c33ece441eda4dea6e5acf1a852975  mac1.out
```

Negative control for the layout check, same session: moving `size` to offset 100 prints
`size off=100 MISMATCH` and `layout MISMATCH`.

This is the second capture. The first (ops.txt f9f4a048…, darwin.out 30a4321c…) had NAME_MAX
test names of 251/252 bytes instead of 255/256 and fewer edge cases; it is superseded, not kept.

`mac1.out` is committed byte for byte as `vectors/darwin.out` (our own probe's observed results; A11 text policy).
`vectors/linux.out` is the same model on the Linux builder (Ubuntu 24.04, kernel 7.0.0-1017-azure, ext4 or overlay, Python 3.12.3),
kept only to show where a Linux host model would have been wrong for Darwin.
