# I02 independent verdict · FAIL

Base `1fbfc72b`, Darling `2e20fd3`, arm64 CLI. [Draft #340](https://github.com/diggerhq/triol/pull/340).

| Acceptance clause | Grade | Observation |
|---|---|---|
| Reproduce the build and every row | PASS | 398/398 rows reproduced from 885 arm64 images. Only the recorded hdiutil link failed (missing DiskArbitration). |
| Load with L04 and pass G3 | FAIL | 0 loads, 0 passes, 398 not-run. No Darling entry reached EL0. |
| Reject unreproducible rows | PASS | The verifier rejected an invented path, wrong install name, wrong type and missing Ninja failure. |
| QEMU evidence against reference, T0 traps | FAIL | 0 Darling T0 UNSUPPORTED records. No comparison was possible. |

## First launch blocker

The first store refusal reproduced with the rebuilt libSystem and actual re-export images, substituting L04. The final libSystem row lists 36 unique re-exports.
With jq, dyld and libSystem this needs at least 39 slots. C05 refused slot 33
(`libcommonCrypto`) both with real images and with zero-byte placeholders for Darling paths. Staging libSystem, libobjc, CoreFoundation and Foundation first moved the same refusal to `libsystem_blocks`.

An empty arm64 executable linked solely against the generated L04 library stops in C05 before boot.
The loader rejects command 29 (`LC_CODE_SIGNATURE`) **in L04**. Only the probe executable
uses C05's unsigned fixture flags and LINKEDIT rounding. The library is untouched.

Separately,
C05 refused the unchanged A03 jq 1.8.2 at `thread_local_variables` on all 15 D01 argument
lists, before dependency resolution or stdin. These are diagnostics only. There are no
outputs, exits or file effects to compare with the native 26B131 profile in
`qa/external/expected` under the `qa/reference` rules. The sealed holdout was not run.

Both QEMU **controls** passed at two slides (Debian trixie, LLVM 19.1.7, QEMU 10.0.13).
C05 runs its C04 fixture. L04 uses its own test kernel. Its 50 `L04 K UNSUPPORTED`
lines per slide are outside the T0 protocol. From [the excerpts](observed.txt):

```
C05 K BOOT
C05 K EXIT status=37 via=libSystem pc=0x2000002bc el0_traps=6 el1_traps=0 done
L04 K SVC 1330 MSG 180 NOTES 0
L04 K END
```

C05/K08 should verify and admit an intact signed L04 dependency and reject a
tampered copy. Then retest the store bound and A12 TLS handling before rerunning G3.

## Replay from the repo root

The first run stopped after 3,195 of 17,952 Ninja actions. Two continuations
used the same output tree and locally saved build environment with 330 s and
420 s limits. The last run exhausted the graph. Only hdiutil failed.

```sh
d=research/darling-userland
"$d/run.sh" /tmp/i02-out
# After a timed interruption, resume in the configured container with
# timeout 420 ninja -C /out/build -k 0 -j 16 >>/out/logs/ninja.log 2>&1
# python3 -I /i02/inventory.py /out/build /out/inventory.json
RESULTS=/tmp/i02-out "$d/check.sh"
export PATH=/usr/lib/llvm-19/bin:$PATH
research/targets/acquire.sh jq-1.8.2-macos-arm64 /tmp
python3 -I runtime/start/tools/run.py --out /tmp/c05
python3 -I runtime/libsystem_kernel/tools/run.py --out /tmp/l04
# /tmp/jq-macos-arm64 is the untouched A03 asset. preflight.py verifies its digest.
python3 -I "$d/eval/preflight.py" runtime/start/target/debug/tstart \
  /tmp/c05/build/dyld /tmp/l04/libsystem_kernel.dylib /tmp/jq-macos-arm64 /tmp/pre /tmp/i02-out/build
# Expected exit 1, unsupported_command
"$d/eval/probe.sh" /tmp/probe /tmp/l04/libsystem_kernel.dylib /tmp/c05/build/dyld
"$d/eval/check.sh"
```

For the full check, extract the gzip tar at `results.json` → `archive` on Modal volume
`tirol-reference` and set `EVIDENCE` to the extraction directory. A passing check means
the evidence matches this failed evaluation.
