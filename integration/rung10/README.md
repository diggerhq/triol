# Rung 10 draft (X02-2)

**Blocked on X02-1.** At 8f58e08853e177807f4ab4dcb4d9d3ced4dfa16c
`git ls-tree -r 8f58e088 integration/wl-hello` lists only vector.json.
The pinned copy in tests/ describes a 320×200 buffer at physical (64,48)
scaled 2× on an 800×600 output. The verifier checks every RGB triplet,
including the background outside [64,704) × [48,448).

Run `integration/rung10/check.sh` from the root with Python 3.10+, QEMU
virt-8.2 (tested with 11.1.2) and rustup 1.90.0 with
aarch64-unknown-none-softfloat. It replays the saved **fixture** bundle
r10-8ab321eb, then boots two EL1 test images on M01 using separate fresh
A08 challenges. The fixtures synthesize the transcript and paint either
the expected pixels or just the background. Neither runs a user task,
Wayland or the compositor. E07 checks the serial echo before the QMP
checkpoint and binds the dump hash to the run. The tests reject a stale
ticket, swapped PNG, background alone, displaced window, incorrect dimensions
and edge corruption. Identical PNGs alone cannot establish freshness.
The published test ledger is for replay only.

## Once X02-1 supplies its ELF and expected T0 JSON

From the repo root, with ELF and EXPECT pointing to those inputs, run:

```sh
out=$(mktemp -d)
python3 -B -m integration.rung10.draft "$out/ledger.jsonl" capture "$ELF" "$EXPECT"
# Recheck using the ticket printed by capture, kept independently of the bundle.
python3 -B -m integration.rung10.draft "$out/ledger.jsonl" verify "$TICKET"
```

The image must read the 16 bytes at 0x41000000, echo CHALLENGE in T0 DATA,
flush the committed surface and hold it through T0 END. Compare any updated
X02-1 vector with the pinned one before use. E07 currently inserts ramfb
in its recorded command. The local QEMU launcher replaces that device with
X01's modern virtio-mmio GPU and logs the actual display arguments to A08
stderr. Retire it when E07 supports device selection. Use trusted local
bundles and ledger only. This tool never accepts tickets or assigns grades.
The evaluator must make a separate recording with a private fresh seed.
