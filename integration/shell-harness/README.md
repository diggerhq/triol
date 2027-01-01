# I05-1 shell sessions

From the repository root run `integration/shell-harness/check.sh` (Python 3.10+,
Bash and standard Linux tools, optional zsh). Add `--qemu` for a fresh B06
boot using the repository Rust toolchain, LLVM and QEMU with virt-8.2.
The host check opens real controlling PTYs and replays the committed Linux
QEMU recording offline. Its serial-shell envelope fixture is test data only.

## Record and check

From this directory, with a new absolute scratch directory:

```sh
d=$(mktemp -d)
./build.sh "$d"
python3 harness.py boot "$d/target/aarch64-unknown-none-softfloat/debug/tirol-raw" "$d/boot.cast"
python3 harness.py admit "$d/seen" "$d/boot.cast"
python3 harness.py pty "$d/ref.cast"
python3 harness.py pty "$d/run.cast"
python3 harness.py admit "$d/seen" "$d/run.cast"
python3 harness.py compare "$d/ref.cast" "$d/run.cast"
```

Boot runs A08's actual T0 judge and generic loader at 0x41000000.
It requires a passing replay before exporting serial events, with original
timestamps, to a cast. The sibling .cast.json retains stderr, the ELF hash,
the seed and the stop reason. Reproduce the checked-in example from the root
with `python3 -m qa.runner.t0 replay integration/shell-harness/evidence/boot.cast.json`.
The B06 guest ends at T0 END. Boot casts cannot grade a shell.

Use one persistent, trusted ledger directory across submissions. Admit each
new candidate once before comparison. Admission validates the capture and
exclusively creates a file named by its derived challenge. Copying or renaming
a cast cannot bypass that check. Compare is repeatable and also rejects an
identical reference/candidate challenge. A fresh ledger has no history.
These checks assume trusted capture tooling and storage. A cast is unsigned.
PTY challenges identify recordings only, with no guest attestation.

## Reference placeholder and guest prerequisite

The Mac reference remains **pending**. Coordinator capture command on the
approved host, from this directory, with a fresh path outside Git:

```sh
python3 harness.py pty --shell zsh "$HOME/i05-reference.cast"
```

Keep the original cast and its hash with the OS build, architecture and zsh
version. The PTY uses an empty temporary home containing files alpha and beta,
80x24, LC_ALL=C, TERM=dumb, PATH=/usr/bin:/bin and PS1='I05> '. Bash disables
profiles, rc and editing. zsh uses -df +o zle +o promptsp +o promptcr -i.
Use the same setup in the guest. No Apple output belongs here.

`python3 harness.py serial SHELL_ELF run.cast` uses A08's QEMU command and
challenge derivation with bidirectional stdio. This mode needs a future
raw serial shell image. Its **provisional** startup assumption is the 32
lower-case hex characters read from the loader page, LF, then the fixed
prompt. This is separate from T0. No shared protocol change is implied.
Running serial mode on the B06 ELF fails before step 1 (T0 records, no prompt).
The coordinator must confirm the startup interface when a shell exists.

## Comparison format

One UTF-8 asciicast v2 JSON header (version 2, width 80, height 24) with
an i05 object (v 0, kind pty/serial/boot, A08 seed and challenge in hex,
script SHA-256 for sessions), followed by one [seconds, "i" or "o", text]
JSON array per line. Captures use exclusive creation. Short UTF-8 text only,
1 MiB console output, 8192 event threshold and 8 MiB cast read limit.

i05.json gives delays in milliseconds before writing each line plus CR or
control key (^Z = 0x1a, ^C = 0x03). Wait up to ten seconds for a prompt
unless wait_prompt is false (the foreground job owns the terminal).
Capture another 100 ms after the last prompt. End the session there.

Verify script hash and exact inputs. Ignore nondecreasing finite timestamps
and output chunk boundaries within each input interval. Remove only the
verified serial startup challenge. Set the prompt at source and retain it
byte for byte. Fold CRLF to LF after reassembly. Bare CR, command echo,
whitespace, escapes, job messages and final newlines remain significant.
Differences report the step (0 before input) and zero-based byte offset.
