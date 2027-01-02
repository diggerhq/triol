# I04-1 userland licence evidence

The 39 reports cover 27 direct submodules, Swift inside CoreFoundation, ten
directories in Darling and the L04 replacement. The 40 labels are engineering
findings for review. They do not clear distribution or gate internal builds.

Run `./check.sh` offline. Reproduce one report from this directory with Git,
Python 3.10+ and an empty directory per fork. Use the exact case in forks.json.

```sh
name=compiler-rt
dir=$(mktemp -d)
./fetch.sh "$dir" "$name"
python3 -IB scan.py verify "$dir/darling" --fork "$name"
# To update that report, replace verify with scan. Review and push before the next.
python3 -IB scan.py labels
./check.sh
```

Each report stores a tree digest and I01's regular-file inventory at the pin.
I01 follows resolvable file links. Broken links, including CF header aliases
into the separately fetched Swift checkout, are not extra source files.
`files` maps paths to [licence, evidence]. Replace entries with
`stock_differences` to reconstruct unmodified I01 results. The local rules
recognize full GPL/LGPL v3 texts and MPL before incidental mentions of AGPL,
and retain the Swift Runtime Library Exception (Swift LICENSE line 205).
I01 itself is unchanged. L04 uses its provenance sidecar for unlabelled files.
The tests reproduce the stock AGPL misclassification and reject a planted GPL
source in libdispatch and an AGPL label on CoreFoundation by name.

The Darling inputs are 1,906 unique compiled paths. The three host-bridge
trees excluded in forks.json account for the other 966 non-generated paths.
L04 adds two tracked units from tools/run.py. Generated units, link results
and transitive header obligations need separate review. The shared libc and
libsystem trees split by libdarwin/ and containermanager/ respectively, per
their CMakeLists.txt. Counts are unique paths, not object counts.

## Compiler-rt

At b9cde1220085 the only GPL wording found by
`git grep -ilE 'general public license|\bGPL(v?[23])?\b'` is in
[lib/builtins/LLVM-LICENSE.TXT](https://github.com/darlinghq/darling-compiler-rt/blob/b9cde1220085b4c669d1aff700f2db4ada979008/lib/builtins/LLVM-LICENSE.TXT#L216-L219).
The LLVM exception permits waiving conflicting Apache terms for combinations
with GPLv2 code. It grants no GPLv3 licence. Neither I01 run reproduces a GPL
hit in the 1,959 files. I01 reports MIT on all 158 compiled paths. The upstream
MIT/UIUC choice remains available. The original detector's exact cause is unknown.

## Counsel list

Use labels.json for the exact paths. The 373 GPL findings across 16 libraries
include directory fallbacks. Review those grants, especially corecrypto and libm,
before relying on them. Foundation has 84 GPL findings and CF has 12 on the
merged I04 input. I01 flags incompatible combinations in CF, dyld, libc,
libsystem_coreservices and libm. Review the six APPLE_NON_OPEN_TERMS flags in
libsystem, cctools, libc and libplatform, and the 101 unclassified inputs
(including all four libclosure files). Unknowns remain visible even where
confirmed licences form a label. An AND records co-occurrence only.

## Coordinator integration

`python3 -IB scan.py check` compares the actual I04 map (snapshot on older
branches). It rejects 33 labels at d7006add. Only the coordinator can change
I04. From the combined repository root apply the supplied generator patch
and regenerate the decisions. This also runs the independent I04 checks.

```sh
git apply research/userland-licence-scan/i04.patch
python3 -IB research/userland-choice/decide.py write
research/userland-choice/check.sh
python3 -IB research/userland-licence-scan/scan.py check
```
