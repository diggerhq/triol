# tirol-readback (X01-1)

Host-side frame readback grader for the Tirol guest display, for X01 (compositor) and X03
(shell). It captures the virtio-gpu scanout with QMP `screendump` at named checkpoints the
guest announces, compares each capture with an expected frame under a documented tolerance,
and reports the first differing rectangle. Python standard library only.

![focus checkpoint, stale-rect build](evidence/neg-stale-pci-focus.png)

```sh
desktop/readback/check.sh            # grader tests (fake QEMU), guest fmt/clippy/builds
desktop/readback/check.sh --qemu     # + positive on virtio-gpu-pci and -device, stale negative
```

Needs Python ≥ 3.10 and Rust 1.90.0 with `aarch64-unknown-none-softfloat`, `clippy`,
`rustfmt`; `--qemu` also needs `qemu-system-aarch64` ≥ 8.2 with `virt-8.2` and virtio-gpu
(Debian trixie `qemu-system-arm`; no extra packages). Builds go to `build/x011*`.

## Using it from X01 / X03

```sh
python3 desktop/readback/readback.py run --elf <guest> --spec <spec.json> --out <dir> [--case pci|mmio] [--qemu-arg ...]
python3 desktop/readback/readback.py compare <capture.png|ppm> --spec <spec.json> --checkpoint <name>
python3 desktop/readback/readback.py compare <capture.png|ppm> --expect <reference.png|ppm> [--channel N --pixels N]
```

Exit 0 when every checkpoint passes, 1 on a failed frame or protocol, 2 on bad input. `run`
writes `report-<tag>.json`, `serial-<tag>.txt` and one `<tag>-<checkpoint>.png` per capture;
`compare` prints the report. QEMU runs `virt-8.2` (highmem off), TCG, one vCPU, 256 MiB,
`-display none`, serial on stdio; `$QEMU` and `$TIROL_MACHINE` override as elsewhere in the
repository. A guest that needs other devices passes them with `--qemu-arg`.

### Checkpoint protocol (guest side, serial, ASCII lines, LF)

| Line | Meaning |
|---|---|
| `RB CHECKPOINT <name>` | The frame for `<name>` is complete on the host (transfers and flushes returned). The guest then **blocks until it reads one byte** from its console: the host's ack, sent after the screendump. |
| `RB DONE` | No more checkpoints. |
| `RB FAIL …`, `RB PANIC …` | Guest failure; fails the run. |

Other lines are recorded and ignored, so the grader coexists with `T0` records. The host
requires the checkpoints in spec order, exactly once each, followed by `RB DONE`, within the
timeout (default 120 s). A checkpoint line is only a trigger: the verdict comes from the
pixels, never from what the guest says.

### Spec (`v: 0`)

```json
{"v": 0, "width": 320, "height": 240, "tolerance": {"channel": 0, "pixels": 0},
 "checkpoints": [{"name": "desktop", "background": "#1e2a38",
   "rects": [{"name": "window-a", "x": 16, "y": 32, "w": 128, "h": 96, "color": "#3a7bd5"}],
   "ignore": [{"x": 0, "y": 0, "w": 40, "h": 16}], "tolerance": {"channel": 2, "pixels": 10}}]}
```

- Rectangles are half-open, painted in order (later ones cover earlier ones), and must lie
  inside the frame. Colours are what the host framebuffer shows, `#rrggbb`.
- Instead of `background`, a checkpoint may give `"reference": "<file.png|ppm>"` (relative to
  the spec) as the base frame, with `rects` painted over it. That is how a compositor with real
  window content grades: capture once, review the PNG, commit it as the reference.
- `ignore` rectangles are excluded (a clock, a blinking caret).

### Tolerance

A pixel differs when any of R, G, B differs from the expected value by more than
`tolerance.channel` (0–255) and it is not ignored. A checkpoint passes when at most
`tolerance.pixels` pixels differ. The default is exact (0 and 0): virtio-gpu 2D with
`B8G8R8X8` is lossless through `screendump`, so any difference is a real one. Raise it only for
sources that are not exact (scaling, dithering, GL paths), per checkpoint, and say why in the
spec. A size mismatch always fails.

### Report

For each checkpoint: verdict, number of differing pixels, the count per expected element
(`by_element`), and `first`, the first differing rectangle:

- `rect`: bounding box of the 8-connected differing region containing the first differing
  pixel in raster order (top to bottom, left to right);
- `element` and `element_rect`: the expected rectangle (or `background`) that owns that pixel;
- `expected` and `got`: the colours at that pixel;
- `stale_from`: when the captured pixels inside `rect` equal the expected frame of an earlier
  checkpoint (most recent first), that checkpoint and the element it had there. This is the
  signature of a missed damage region.

## Evidence

The guest (`guest/`) uses M01's `Gpu` over virtio-mmio or virtio-pci (same probing as M01's
harness, M01's `entry.S` and `link.ld` unmodified). It creates one 320×240 `B8G8R8X8` resource,
draws a scene of named rectangles into its backing, and pushes each checkpoint with
`TRANSFER_TO_HOST_2D` plus `RESOURCE_FLUSH` of the damaged rectangles only (the whole frame for
the first):

| Checkpoint | Scene | Damage sent |
|---|---|---|
| `desktop` | panel, window-a (blue), window-b (orange), cursor at 100,180 | whole frame |
| `focus` | window-a dims to `#7a8794`, window-b brightens to `#f0a040`, cursor moves to 240,200 | window-a, window-b, old cursor, new cursor |
| `closed` | window-b gone | window-b |

`vectors/rects.json` describes the same frames independently (written by hand from this
table, not generated from `guest/src/scene.rs`).

| Case | Build | Expected | Result (`evidence/`) |
|---|---|---|---|
| `pci` | default, `virtio-gpu-pci` | 3 of 3 checkpoints match exactly | pass |
| `mmio` | default, `virtio-gpu-device` | 3 of 3 checkpoints match exactly | pass |
| `neg-stale-pci` | `--features stale-rect`: at `focus` window-a is recoloured in the backing but its transfer is skipped | `desktop` passes, `focus` fails naming window-a | `focus`: 12288 px differ; first rectangle x=16 y=32 w=128 h=96 in `window-a`, expected `#7a8794` got `#3a7bd5`, stale from `window-a` of `desktop` |

`closed` also fails in the negative build, for the same stale rectangle (nothing re-sends it).
`check.sh --qemu` asserts the negative's report field by field. `test_readback.py` (22 tests,
no QEMU) covers the comparison (stale vs wrong, raster-first region, 8-connectivity, channel
tolerance, pixel budget, ignore, size, reference images), PPM and PNG decoding (all five
filters, RGBA), spec rejection (out-of-frame, empty, non-integer rectangles, bad colours, bad
names, duplicates, wrong version) and the protocol against a fake QEMU (`tests/fake_qemu.py`):
a correct frame passes, a stale or wrong frame behind correct checkpoint lines fails, and a
missing `RB DONE`, early `RB DONE`, out-of-order or extra checkpoint, `RB FAIL`, `RB PANIC` or
timeout each fail.

`evidence/` holds one `check.sh --qemu` run on the thread host (QEMU 11.1.2, Rust 1.90.0,
`environment.json`); CI repeats it on `debian:trixie-slim` with QEMU 10.

## Limits

- 2D scanout only. On `virtio-gpu-gl-pci` (Venus) QMP `screendump` has no 2D surface (see
  M01's README), so a GL scanout cannot be read back this way yet.
- One scanout (head 0); `screendump` takes `device`/`head` arguments if a later ticket needs more.
- The grader's pure-Python compare is fine to about 1024×768 (seconds); larger frames would
  want a faster path.
- The ack uses the PL011 receiver, so the guest's console must be readable. A guest without a
  receiver can instead print the checkpoint and stop with PSCI after its last one; only the last
  frame is then graded reliably.
