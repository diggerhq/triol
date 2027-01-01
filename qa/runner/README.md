# qa/runner

Two separate host runners.

- `boot.py` — the trusted five-line `TIROL` boot probe used by `make boot/smoke/bench`. Unchanged by A08; it cannot satisfy G1.
- `t0.py` — the T0 verdict runner for G1 (ticket A08). It launches one process, gives it a fresh 16-byte challenge through a reserved file, reads the v0 serial protocol from the process's stdout and writes one replayable JSON record.

## Test

```sh
qa/runner/check.sh            # from the repository root; host only, no QEMU, ~5 s
```

It runs `python3 -m unittest -v qa.runner.test_t0 qa.runner.test_boot` and replays the committed records.

## Use

```sh
# any process; {challenge} becomes the path of the fresh challenge file
python3 -m qa.runner.t0 run --out run.json -- ./my-guest {challenge}
# QEMU virt TCG; the generic loader puts the file at the reserved input page
python3 -m qa.runner.t0 qemu build/.../tirol-kernel --input-addr 0x50000000 --out run.json
# re-derive a verdict from a record alone
python3 -m qa.runner.t0 replay run.json
```

Exit codes: `run`/`qemu` 0 pass, 1 boot or guest failure, 2 harness failure; `replay` 0 reproduced, 3 not reproduced.

## What a run does

1. Refuses to write over an existing record (stale log). Draws a random 32-byte seed; the challenge is `sha256("tirol-t0-challenge-v0\0" ‖ seed)[:16]`, so a replay can check it.
2. Writes the challenge to a new mode-0400 file in a fresh temp directory (`O_EXCL`), substitutes its path for `{challenge}`, launches the command with stdin closed, and deletes the file afterwards.
3. Feeds every stdout (serial) and stderr chunk, in arrival order, to `Judge`. Only stdout can carry records; stderr is size-bounded and never parsed.
4. Stops on the first violation, on timeout, on EOF, or a short grace period after `T0 END` (extra bytes in that window fail). It records whether the guest exited by itself after END (`guest_exit`) or the host stopped it (`host_stop`). The process exit code is recorded but never used as the guest status.

The verdict is a pure function of the event list and the stop kind, so `replay` feeds the same chunks to a new `Judge` and must get the identical verdict. It also checks the seed→challenge derivation and the serial SHA-256.

## Verdicts

`class` is one of `pass`, `boot_failure` (nothing valid up to and including `T0 BOOT 14`), `guest_failure` (after BOOT), `harness_failure` (launch, challenge file or runner fault). `reason` is a stable code:

| reason | meaning |
|---|---|
| `boot_timeout`, `boot_eof` | no `T0 BOOT` before the deadline / before serial closed |
| `page_shift`, `record_before_boot` | BOOT with shift ≠ 14, or another T0 record first |
| `timeout`, `missing_end` | booted, but no `T0 END` before the deadline / serial closed |
| `truncated_record` | serial ended inside a line |
| `duplicate_terminal`, `missing_terminal` | a launch ended twice, or never ended before the next START/CLEAN/END |
| `wrong_challenge`, `stale_challenge`, `short_data` | DATA payload differs, equals an earlier run's challenge, or is a prefix of it |
| `wrong_status` | EXIT status or FAULT reason differs, or EXIT where FAULT is expected |
| `cleanup_delta` | CLEAN deltas differ from expected |
| `panic` | a `T0 PANIC` record or any line containing "panic" |
| `malformed_record`, `untyped_output` | bad grammar (field count, double space, upper-case hex, leading zero, non-ASCII, a second record glued onto a line) / non-T0 line after BOOT |
| `bad_launch`, `duplicate_boot`, `duplicate_record`, `unexpected_record`, `missing_record`, `unsupported` | sequence or template mismatch |
| `extra_after_end` | any serial byte after END |
| `excessive_output`, `line_too_long` | serial, stderr, pre-BOOT chatter, DATA payload or a line over its limit |
| `launch_error`, `challenge_error`, `harness_error`, `profile_error` | harness failures; `profile_error` = QEMU missing or the board (default `virt-8.2`) not offered, checked before launch |

Firmware chatter is ignored only before the first record; chatter containing "panic" still fails boot.

## Files

- `t0.py` — judge, runner, QEMU profile, replay, CLI
- `mock_guest.py` — scripted mock process that reads the challenge file (test configuration only)
- `vectors/t0_cases.json` — machine-readable vectors: 45 recorded streams with the expected class and reason
- `vectors/records/*.json` — example run records (fixed seed), replayed by the tests; `python3 -m qa.runner.vectors.make_records` regenerates them
- `test_t0.py` — vectors live and on replay, 200 random fragmentations of the success stream, 132 generated single-line mutations, tamper checks, harness failures

## Limits and open points

- `T0 PANIC …` and `T0 UNSUPPORTED <launch> <selector>` are proposed record shapes; contracts v0 names panic lines and unsupported operations but gives no format.
- The reserved input page address comes from A01's layout manifest, which is not merged; `--input-addr` is required until then.
- Only one expected sequence (`g1-success`) is built in; other tests pass `--expect-file`.

Original code written for Tirol under the project policy; no external sources imported. Standard library only (Python ≥ 3.10).

## Real QEMU evidence (Modal, 2027-01-01)

`evidence/modal_run.py` builds the starter kernel and runs QEMU 10.0.13 (Debian trixie, `virt-8.2`, TCG) in a Modal sandbox; `evidence/modal-qemu-run.log` is its output. Observed:

- starter kernel (sha256 `e639e91a…`) through `t0 qemu --input-addr 0x50000000`: `boot_failure boot_timeout` (it prints TIROL chatter, never `T0 BOOT`); `evidence/qemu-starter-kernel.json` replays to the same verdict.
- `TIROL_MACHINE=virt-99.0`: `harness_failure profile_error`. On Debian 12's QEMU 7.2, which lacks `virt-8.2`, the runner said `boot_eof` before the preflight existed.
- `-device loader,file=…,addr=0x50000000,force-raw=on` puts the 16 challenge bytes at 0x50000000 (monitor `xp` before the CPU starts); without it the page reads zero.

No kernel emits T0 yet, so no guest pass exists. 0x50000000 is a placeholder until A01 publishes the reserved input page.
