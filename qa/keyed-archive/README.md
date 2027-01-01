# N05-1 keyed archive QA suite

Run from the repository root on Linux with Git, tar, a C11 compiler and
Python 3.10+ (standard library only).

```sh
qa/keyed-archive/check.sh
python3 -I qa/keyed-archive/verify.py --vectors | sha256sum
```

The script fetches the exact N05 commit from origin if missing, then builds
its coding sources, tc_tool and test-only N02 stub graph in a temporary
directory. No local Foundation files are used. See evidence.txt for the
host run. Guest execution and Apple interoperability remain untested.

The second command hashes the v0 JSON corpus. Omit the pipe to inspect
each input in hex, tc_tool mode and expected error. Zero requires identical
output bytes on the first round trip, including key order, UID sharing and
the NSMutableArray → NSArray → NSObject chain. Cycles through keyed UIDs
are legal. Cycles in the underlying plist containers must fail.
Malformed cases require exit 1, empty stdout and the corresponding
plist/envelope (3840) or coder (4864) diagnostic. A crash or timeout fails.
The test-only negative control truncates UID 4294967297 to slot 1 and
must be caught accepting the malformed archive.

Original Apache-2.0 fixtures based on public bplist00 and NSKeyedArchiver
format conventions, using Python's [plistlib](https://docs.python.org/3/library/plistlib.html)
for binary serialization and hand-built object tables for malformed plists.
No third-party code or reference archives imported.
