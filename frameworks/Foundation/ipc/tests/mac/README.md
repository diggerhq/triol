# Mac capture for N08 (not run: no Mac in this lane)

On an authorized reference Mac (arm64; record macOS and Xcode versions):

```sh
clang -fobjc-arc -framework Foundation -O1 -o n08_probe tests/mac/n08_probe.m
./n08_probe positive > mac.positive; diff -u tests/expected/positive.txt mac.positive
./n08_probe negative > mac.negative; diff -u tests/expected/negative.txt mac.negative
sw_vers; xcodebuild -version; shasum -a 256 n08_probe
```

Then run the same Mac-built binary in a Tirol guest once K11, L14, N02, N03 and the
Objective-C runtime land, and grade the guest output with the same diffs. If the Mac
disagrees with `tests/expected/`, the Mac wins: send the diff to the coordinator
rather than editing the reference silently.

The probe's XPC service is an anonymous listener in the same process. A bundled
XPC service (launchd-declared) is a later child job.
