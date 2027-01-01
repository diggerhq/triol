# C03-1-1 · LC_UUID host fixtures

From the repository root, run `qa/c01-chain/uuid/check.sh` with Git, Python 3,
tar and Cargo. To keep the images and v0 manifest, run
`python3 -I qa/c01-chain/uuid/generate.py OUT` with a fresh output directory.

The generator uses the committed C03 synthetic arm64 executable and two dylibs
from `runtime/linker/fixtures/gen.py`. Each manifest case records SHA-256 per
image, expected loader verdict, the image set A12 plans (`plan_from`) and an
edit to the main image's ignored command IDs. Plans are materialized in memory.
Malformed sizes and duplicates use their own plans so a stale plan cannot mask
a missing check. Bad header bounds/counts and the command-shaped UUID payload
reuse the distinct set's plan.

The check compares two output trees byte for byte. It snapshots the checked-out
HEAD's linker, planner and dependencies with git archive, then uses C03's host
machine helper and public load API. Rejections must leave mappings, frames and
hardware actions untouched. Only the temporary copy is mutated for the second
build. Exactly one discrepancy must appear, acceptance of duplicate_uuid.
This is host evidence only. No guest execution or signing claim.

Original Apache-2.0 test code and mutations based on the repository's C03
fixtures, loader and A12 interfaces. No SDK or external binaries.
