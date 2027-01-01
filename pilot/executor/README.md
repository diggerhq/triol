# P02 disposable guest job executor

A local, offline job API. Each job gets its own fresh QEMU guest:

1. The workspace is staged into a fresh read-only **input** volume.
2. The shared **base** volume is attached read-only.
3. A fresh, writable **scratch** volume is created with a random nonce.

The executor then waits under limits, reads logs and approved artifacts back from the scratch image, classifies the result and deletes everything the job touched. It uses F09's accepted virtio job I/O (`drivers/virtio`). The guest is F09's bare-metal harness, as a trusted fixture.

```
Executor(guest_elf, base_dir)              # stages base.img once, 0444, digest pinned
  .run(JobSpec(workspace, argv, artifacts, Limits(...))) -> result dict
  .cancel(job_id)                          # from any thread; SIGINT/SIGTERM in the CLI

executor.py run --request REQ.json --out DIR
executor.py run --workspace DIR [--artifact NAME]... [--timeout S] [--scratch-kib N] \
                [--max-output-kib N] --out DIR -- f9-script LINE...
```

`--out` receives `result.json`, `serial.txt`, `logs.txt` and `artifacts/` (approved names only). Exit codes:

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | any other verdict |
| 2 | bad request |
| 3 | blocked: the request needs a guest capability that is not accepted yet (no `result.json`) |

## Verdicts

Success requires every one of these:

- QEMU exited 0.
- The serial output begins with `F9 BOOT` and ends with `F9 OFF`, with no panic.
- The host parse of the scratch image (`twv.extract`) finds a valid END terminator with status 0 and this job's nonce.
- The serial JOB line agrees with the scratch image.
- The guest saw exactly `base ro=1, input ro=1, scratch ro=0`.
- Output, each artifact and the serial output are within their limits.
- The base and input images are unchanged.
- The job was not cancelled and did not time out.
- Teardown removed the job directory.

Any other outcome gets one failure verdict, chosen in this order: `cancelled`, `timeout`, `infra_error`, `output_too_large`, `guest_crash`, `protocol_error`, `disk_full`, `job_failed`. `reasons` lists every observation. Artifacts are released only for `success` or `job_failed`. The verdict comes from the image bytes, never from the guest's own report.

## Isolation

- **No network.** QEMU runs with `-nodefaults -nic none`. `guard_argv` is an allowlist of every QEMU option and its value: anything else is refused before QEMU starts (`-netdev`, `-virtfs`, `-chardev`, `-qmp`, another `-device`, a fourth drive, another kernel). QEMU's seccomp `-sandbox on,…,spawn=deny` is always on. During the run the executor samples `/proc/<qemu>/fd` and requires zero sockets, and the guest enumerates only the three block devices.
- **No secret.** QEMU gets only `PATH` and `LC_ALL`, and stdin is `/dev/null`. The test puts a canary secret in the executor's environment and checks that it appears nowhere in QEMU's `/proc/<pid>/environ` or in anything returned.
- **No writable host mount.** The only writable file QEMU ever holds (checked across every sample, in every job) is this job's `scratch.img`. No host directory is exposed.
- **No shared scratch.** Every job gets a new `0700` directory, a new scratch image created with `O_EXCL` and a new 128-bit nonce. The guest refuses a used scratch, and the host refuses a foreign nonce. After each job the executor root holds only `base.img`.

## Fixtures

- The F09 guest: `build/f09/.../tirol-virtio`, built by `check.sh`.
- `fixtures.py`: three hand-assembled hostile guests, pinned in `vectors/p02-v0.json`:
  - `hang`: never powers off.
  - `forge`: prints a perfect `JOB END status=0` transcript and never touches the disk.
  - `flood`: writes serial output endlessly.

## Evidence (`check.sh`, all local, QEMU TCG)

| Case | Verdict | Shows |
|---|---|---|
| success | success | approved artifacts match host-computed bytes; unapproved output dropped |
| job-failed | job_failed | `exit 3` |
| guest-crash | guest_crash | guest stops without a terminator |
| script-abort | guest_crash | job aborts on a missing file |
| vmm-killed | guest_crash | QEMU SIGKILLed mid-job |
| forged-serial | guest_crash | a serial transcript claiming success is not believed |
| disk-full | disk_full | 16-sector scratch, FULL terminator |
| oversized-output / oversized-artifact / serial-flood | output_too_large | total, per-artifact and serial caps |
| timeout | timeout | hang fixture, 3 s limit, QEMU killed |
| cancel | cancelled | cancel after 1 s |
| clean-a → clean-b | success | B sees none of A's output, nonce or directory |
| isolation | success | env, sockets, writable files, devices, sandbox |
| concurrent-p/q | success | two jobs at once share nothing |
| stage-1/2 | success | staging is reproducible |
| workspace refused, argv guard | — | symlinks, the reserved `job` name and real argv are refused; 11 hostile QEMU argvs are refused |

**Negative controls.** `TIROL_P02_MUTATE` injects a fault into the executor, and each fault must make its named test fail:

| Fault | Test that must fail |
|---|---|
| `trust-serial` | forged-serial |
| `reuse-scratch` | next-job-clean |
| `no-output-limit` | oversized-output |

`evidence/` holds `results.json`, `check.log`, the negative-control logs and `environment.txt`.

## Stubs

- **C06 (guest exec), not merged.** The F09 fixture cannot start a program, so argv must be `["f9-script", line, ...]` and becomes the F09 `job` script. A request with a real argv, such as P03's stage argvs (`/bin/sh ./configure …`), exits 3 with `blocked: …` and writes no `result.json`, so P03 records the case as blocked. Once C06 and an F09 VFS mount child land, a `tirol` profile replaces `f9_script`: it will stage argv and env into the input volume and launch `argv[0]` from the base image. The limits, isolation and classification do not change.
- **Workspace layout.** The workspace must be a flat directory of regular files, because TWV1 volumes have no subdirectories. Trees such as P01's zlib source need a directory format, which is an F09 follow-up.

## Limits and unknowns

- Tested only on QEMU `virt-8.2` TCG with one vCPU and 256 MiB, on Linux. Isolation is read from `/proc`, so other hosts are unsupported.
- `/proc` sampling happens every 5–20 ms. A file held for less time than that could go unseen. The argv allowlist is the primary control, and sampling is the independent check.
- Guest-visible isolation is only as deep as the fixture can probe: it enumerates virtio-mmio only and does not probe PCI.
- Memory and CPU are fixed by QEMU flags. There is no cgroup limit on the QEMU process itself.

## Commands

```
pilot/executor/check.sh [out-dir]
```

This needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, Python 3 and `qemu-system-aarch64` ≥ 8.2 with seccomp. No network is used.
