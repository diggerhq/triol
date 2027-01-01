# STUB: C05 runtime/start, vendored for C06

A copy of `runtime/start` from C05's PR #41 (branch `worker/C05` at 1966e7c) so C06 can
build before C05 merges. Only the parts C06 uses are copied: `src/`, `guest/`,
`tools/round_linkedit.py`, `Cargo.toml`, `Cargo.lock` and `PROVENANCE.json`. Only the
relative dependency paths in `Cargo.toml` changed; nothing else is edited.

When C05 merges: point `kernel/Cargo.toml` and `fixtures/build.sh` (`C06_START`) at
`runtime/start`, delete this directory and rerun `check.sh`. The C06 result is not
accepted while this stub is in place.
