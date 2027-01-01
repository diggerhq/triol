#!/bin/sh
# C01 capture on the reference Mac. Output goes to ./out at the repo root; keep it out of Git.
# Only out/facts.json, out/a09-host.json, the two summaries and the records are committed.
set -u
cd "$(dirname "$0")/../.."   # repo root (or the unpacked qa/ + fixtures/native/ subset)
O=out
mkdir -p $O
exec > $O/mac.log 2>&1
set -x
sw_vers; uname -a
sysctl hw.model hw.optional.arm64 sysctl.proc_translated hw.pagesize machdep.cpu.brand_string hw.optional.arm.FEAT_PAuth
xcode-select -p; xcrun --show-sdk-version; xcrun --show-sdk-build-version; cc --version; ld -v
pkgutil --pkg-info=com.apple.pkg.CLTools_Executables; xcodebuild -version
/usr/bin/python3 --version
/usr/bin/python3 -m qa.reference.harness host > $O/a09-host.json
/usr/bin/python3 fixtures/native/native.py host > $O/host.json
/usr/bin/python3 fixtures/native/native.py build --out $O/build
/usr/bin/python3 fixtures/native/native.py inspect --exe $O/build/probe --out $O/inspect
/usr/bin/python3 fixtures/native/native.py capture --exe $O/build/probe --build $O/build/build-record.json --out $O/cap-a --repeat 3
/usr/bin/python3 fixtures/native/native.py capture --exe $O/build/probe --build $O/build/build-record.json --out $O/cap-b --repeat 3
/usr/bin/python3 fixtures/native/native.py compare $O/cap-a/records $O/cap-b/records
# a second, independent build: is the build itself reproducible?
/usr/bin/python3 fixtures/native/native.py build --out $O/build2
shasum -a 256 $O/build/probe $O/build2/probe
# derived facts for Git (A11): raw listings above stay in out/, which goes to the private volume
/usr/bin/python3 fixtures/native/native.py facts --from $O > $O/facts.json
echo DONE
