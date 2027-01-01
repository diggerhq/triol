# I08 CI coverage audit

Claimed on `worker/I08` for [I08](../../first-wave/next/I08.md).
Only the coordinator edits the Components matrix. This directory holds the
read-only audit, its tests and the snapshot for review.

## Run from the repository root

Use Python 3.10+ with PyYAML (Debian package `python3-yaml`) and Git.

```sh
python3 -B qa/ci-coverage/test_audit.py -v
python3 qa/ci-coverage/audit.py
python3 qa/ci-coverage/audit.py --workflow /tmp/components.yml
```

Redirect stdout to `qa/ci-coverage/report.json` to refresh the snapshot.
Findings are informational. The audit never executes check scripts or modifies
the workflow. Review each `row` before copying it into the matrix. An empty
`apt` means the job's standard tools suffice for the proposed command.

## Scope

Count each tracked regular file named check, optionally followed by a hyphen
or underscore and suffix, with extension .sh, .bash or .py under an owned
directory in planning/tasks.json. List all matching ticket IDs once per path.
Ignore untracked build output, evidence logs and similarly named siblings.
The count measures invocation, not success or coverage of every mode.

Read jobs.check.strategy.matrix.include with PyYAML and match commands in
run fields, including interpreter arguments and simple shell lists. Inspect
one shell wrapper level for direct calls relative to the repository or
wrapper directory. The mode table records conditional calls in the current
tree. Revisit it when wrappers change. Dynamic paths, deeper dispatch,
arbitrary shell control flow and other workflow layouts need manual review.
Package suggestions use tool names in source, including comments. They can
miss transitive dependencies or include optional tools. K08-1 needs the
fixture builder to supply its input, so the audit also reads its C06 builder.

## Snapshot at e2be3e69

329 tasks, 95 rows, 119 checks. All three proposed commands in
[report.json](report.json) exited 0 locally on Linux x86-64 with Python
3.14.11, PyYAML 6.0.5, Rust 1.90.0 and QEMU 11.1.2.

- K08-1 checked unsigned, signed, tampered, duplicate, malformed and outside fixtures.
- K04 passed five guest runs and one icount run. Dropping the Mach wake
  triggered the expected timeout with the other five cases passing.
- A10-R passed 12 tests.

Five manual comparisons against the matrix and shell sources:

| Ticket | Evidence |
| --- | --- |
| A02 | Direct Python invocation with --llvm. Removing just this row from a copy adds only spec/arm64/check.py. |
| K11-3 | tools/with-deps.sh calls the staged kernel/bsd-proc/check.sh. |
| B07 | kernel/launch/check.sh calls qemu/check.sh unconditionally. |
| F07 | The --qemu row reaches qemu/check-qemu.sh. |
| K04 | The host row omits --qemu, so qemu/check-qemu.sh is missing. |

Adding all proposals to the copy leaves zero missing checks. Independent
review remains with the coordinator. No guest compatibility claim.

Original Apache-2.0 support code. The snapshot derives from the repository
registry, tracked paths, scripts and Components workflow. No vendored inputs.
