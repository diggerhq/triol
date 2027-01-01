# Mac reference for L07: not captured

This ticket ran with no Mac (worker rules: no Modal, Mac or cloud). The Tirol side is
pinned in `guest-transcript.txt`; the Mac side is **pending** and nothing here claims a
match. To capture it on an arm64 Mac (macOS 14+), from `runtime/libmalloc/`:

```sh
for t in zones wrongzone doublefree; do
  clang -O2 -Wall -Itests -o /tmp/l07-$t tests/$t.c
  MallocNanoZone=1 /tmp/l07-$t > /tmp/l07-$t.out 2>&1; echo "$t status $?" >> /tmp/l07-$t.out
done
sw_vers; uname -a
```

What to compare with `guest-transcript.decoded.txt`:

| Line | Must match | Known or expected difference |
|---|---|---|
| `zones count_delta=1 named=L07Zone` | yes | |
| `zones empty in_use=0` | yes | |
| `zones allocated=72 freed=24 live=48 in_use=48 foreign=0 each_once=1` | yes (the brief's "counts") | |
| `zones stats blocks_in_use=48 size_in_use_matches=1` | yes | |
| `zones size null=0 stack=0 default_name=DefaultMallocZone` | yes | |
| `zones good_size …` | record only | Mac quanta above 1008 and the small/large boundary are not public; Tirol uses 512-byte small quanta up to 15360, then pages |
| `zones drained in_use=0 blocks_in_use=0`, `zones PASS` | yes | |
| wrongzone: `<name>(<pid>,0x<tid>) malloc: *** error for object 0x…: pointer being freed was not allocated`, then `*** set a breakpoint in malloc_error_break to debug`, then SIGABRT (status 134) | text up to the address, and the abort | pid, thread id and address differ; Tirol prints thread id 0 (no pthread yet) |
| doublefree: same diagnostic and abort | as above | macOS may report a double free of a tiny block differently on some releases; record what it prints |

`tests/unsupported.c` is guest only: on the Mac `malloc_zone_print` is implemented.
Once captured, the coordinator records the Mac output as a reference profile; the Tirol
transcript is not edited to fit it.
