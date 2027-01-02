# Rung 11 draft

[Q03-4](../../first-wave/next/Q03-4.md) claimed on `worker/Q03-4`.
**Blocked before main.** No G7 verdict. Run `integration/rung11/check.sh`
from the repository root on Linux with Rust 1.90.0 (rustup, aarch64-unknown-none-softfloat),
QEMU virt-8.2 TCG with virtio-gpu, LLVM/Clang/lld 19+, build-essential,
git, curl, dpkg, pkg-config, Python 3.10+, Pillow and development packages
for expat, libffi, HarfBuzz, FreeType and ICU. The script fetches missing
pinned commits and Q03-3's hash-checked Debian font package in the build.
A zero status means the recorded failure and harness controls reproduced.

## Saved E07 runs in tests/evidence

- r11-6b04fe3e (fault.jsonl) boots Q03-3's original hello.macho in C06
  with X02-2's virtio-gpu launcher. The diagnostic checkpoint is T0 FAULT.
  At launch 1 A12 rejects LC_RPATH before the first DATA. QMP returns a
  640×480 screen and E07 rejects it as unbound_challenge. Q03-3's absolute
  install-name control reaches MISSING_DYLIB in C06. L02 and C06 store
  integration are needed before Q03-3 can demonstrate guest drawing.
- r11-f97206f3 (ledger.jsonl) is an EL1 **fixture**. It displays the client
  region from Q03-3's fresh Linux host compositor readback via M01 and
  synthesizes T0 including the boot page echo. No EL0 or Wayland in this
  guest. The QMP dump at T0 END matches Q03-2's opaque PNG exactly.
  Check every RGB channel at (32,24), 640×160 on 800×600 with peak ≤16/255.
- r11-2b76a84b is a fresh white-window boot (peak 255). Reusing the
  first fixture for that ticket fails stale_challenge. Swapping its PNG
  into the blank bundle fails tampered_screen. Other controls exercise
  a shifted crop and errors of 16 and 17 at the last pixel.

## After Q03-3 supplies a working image and expected T0 JSON

Use trusted inputs, X02-2's gpu-qemu and a private ledger. Keep the ticket
printed by capture separately. Never issue against the published test ledger.

```sh
out=$(mktemp -d)
run() { python3 -B -m integration.rung11.draft "$out/ledger.jsonl" "$GOLDEN" "$EXPECT" "$@"; }
run capture "$ELF" integration/rung10/gpu-qemu
run verify "$TICKET"
```

E07 records ramfb in the command template. X02-2 replaces it at exec and
logs the GPU arguments to A08 stderr. Freshness depends on a trusted capture
and the challenge preceding the dump. Identical pixels alone cannot prove it.
No accept or index writes. An independent evaluator must record again.

## Origin

Apache-2.0 Tirol code. Fixture guest, Cargo files, build and transcript
adapted from X02-2 392b0585cbc33506a24c23e70b22acc3a3198b6b.
Q03-3 0ac5b8f7ce8db3b1c337a765a824d96fde113d1f pins the host framework
and Wayland sources and Q03-2 3d3402d4bee19b661f337415da963e09712dfe00.
Generated screenshots, casts and transcripts use these inputs. DejaVu Sans
2.37 retains the Bitstream Vera terms and public-domain DejaVu changes.
No font or executable is distributed.
