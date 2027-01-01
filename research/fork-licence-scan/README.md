# I04-3 · Per-file licence scan of every selected fork

Claimed on worker/I04-3 at 96583e9a. This is a host-only reconciliation of
I04 selections against I04-1's pinned I01 scans. No upstream source is required.

Run `research/fork-licence-scan/check.sh` from the repository root. Regenerate
with `python3 -IB research/fork-licence-scan/audit.py --write`. Use
`--map FILE` or `--table FILE` to check a candidate without editing the inputs.

## Scope and evidence

[table.json](table.json) joins all 39 Darling targets in
[I04](../userland-choice/license-map.json) to their compiled paths and SPDX
expressions. Each target names its full [I01 scan reports](../userland-licence-scan/reports)
including uncompiled files, revision, evidence and stock scanner differences.
See [I04-1](../userland-licence-scan/README.md) for the source replay and
fingerprint corrections. This check uses those reports offline. It includes
Swift inside CF and splits the two shared trees by target. As in I04, generated
build paths, host bridge replacements and original Tirol code are out of scope.

The audit checks the path set against I04's measured inputs, each file against
the pinned report, counts and the AND of known expressions against the live
map, and CF's GPL paths against I04's separate list. It rejects unsupported OR
expressions. 101 of 1,906 paths have NOASSERTION, including every libclosure
input. They stay visible and contribute no asserted term. An empty set of grants
remains NOASSERTION. Agreement does not resolve those grants, deny flags or
licence conflicts and gives no permission to distribute.

All 158 compiled compiler-rt inputs scan as MIT. Neither the stock nor corrected
scan of 1,959 files supports a GPL-3.0 finding. The
[LLVM exception, lines 215–222](https://github.com/darlinghq/darling-compiler-rt/blob/b9cde1220085b4c669d1aff700f2db4ada979008/lib/builtins/LLVM-LICENSE.TXT#L215-L222)
says “software that is licensed under the GPLv2” in a conditional waiver for
combined software. The GPLv3 attribution is a false positive at this pin.
The earlier detector's exact trigger is unknown.

## Worker return

- I04-3, worker/I04-3, base 96583e9a. Result commit and CI row in the PR.
- Linux x86_64, Python 3.14.11. Commands above generated and checked table.json.
  Input license-map.json SHA-256
  `9a95bd5d5b0e8898ebb5fc84c0433eb1db3e0127960165f4928f8e618f719503`.
- Observed all 39 labels agree. The single relabel and count-preserving swap
  both failed naming CFAppVersionCheck.c. Restoring AGPL-3.0-only failed naming
  CoreFoundation. See test_controls.py for exact mutations.
- Original Apache-2.0 tooling and generated metadata under this directory only.
  No stubs. Proposed I04-3-1 in research/fork-licence-review/ to investigate
  unresolved grants with I01 evidence. Independent review and merge by coordinator.
