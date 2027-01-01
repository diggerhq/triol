# I04 takeover: finish #191 (Choose the userland base)

Requested by Mohamed Habib. The original I04 thread stopped with its fix unpushed, so take over its branch.

- **Branch:** `worker/I04` (PR #191), currently at 68a8388. Check it out and push to the same branch. Don't open a new PR.
- **Owns:** `research/userland-choice/` only. Change nothing else.

## Do
1. **CoreFoundation licence label.** It is wrong at `AGPL-3.0-only`.
   - Label CF from the licence header of each file that is *compiled* into it.
   - The label must contain at least `APSL-2.0 AND GPL-3.0-or-later`. Add MPL-2.0 or Apache-2.0 only if compiled files really carry them. The previous thread measured 75 APSL, 56 MPL-2.0 (the LICENSE default for files with no header), 12 GPL-3.0+ and 2 Apache-2.0 WITH Swift-exception.
   - Report the exact counts you measure.
2. **GPL file list.** Write `research/userland-choice/cf-gpl-files.txt`.
   - List every GPL-3.0-or-later file: the 25 in R03's LICENSE-MAP.json (the compiled ones plus headers and tests).
   - Mark which of them are compiled into CF.
3. **Negative control.** Add it to `check.sh` and the unit tests: the old `AGPL-3.0-only` label must fail with a REJECT, and so must a listed GPL file labelled otherwise.
4. **Fix the 5 FORBIDDEN_MARKER errors** that make CI `verify` red.
   - `measure.py`: apsl-name and gpl-name.
   - `tests/test_decide.py`: apple-license-header, apsl-name and spdx-gpl.
   - Build those strings at runtime (split or hex-decode them) so the raw markers never appear in the files.
5. **Leave the other 39 libraries** on I02's labels. Their per-file scan is follow-up I04-1 (already started).

## Done when
- `sh research/userland-choice/check.sh` passes.
- `python3 policy/provenance/check.py --repo` shows 0 errors.
- The negative control fails as described.
- You've pushed to worker/I04 and reply to the coordinator (cs_39jnw55nwwd2dts8) with the sha and the measured counts.
