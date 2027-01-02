# Mac reference capture (not done: no Mac in L09)

On an arm64 Mac (record macOS build, `clang --version`, `sw_vers`):

```sh
cd runtime/blocks/tests
for t in blocks objects; do
  clang -fblocks -O2 -o /tmp/l09-$t $t.c && /tmp/l09-$t > mac-$t.txt; echo "exit $?" >> mac-$t.txt
done
```

Compare `mac-blocks.txt` with the `[1:1]` lines of `guest-transcript.decoded.txt` and
`mac-objects.txt` with the `[2:1]` lines (exit 0 each). `live_delta` on the Mac counts
`malloc_zone_statistics` blocks, so any runtime-internal allocation shows up there.
Launch 3 is Tirol-only.
