# Mac capture for N03 (not run: no Mac in this lane)

On an authorized reference Mac (arm64, record macOS and Xcode versions):

```sh
clang -fobjc-arc -framework Foundation -O1 -o rl_trace tests/mac/rl_trace.m
for i in $(seq 1 50); do ./rl_trace > mac.$i; done
python3 -I tests/grade.py tests/expected/rl_trace.txt mac.*
sw_vers; xcodebuild -version; shasum -a 256 rl_trace
```

Then run the same Mac-built binary in a Tirol guest once N02, R02 and the
Objective-C runtime land, and grade the guest output with the same command.
If the Mac disagrees with `tests/expected/rl_trace.txt`, the Mac wins: send
the diff to the coordinator rather than editing the reference silently.
