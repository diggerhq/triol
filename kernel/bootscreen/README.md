# tirol-bootscreen (V01)

A graphical Tirol boot screen under QEMU virt: an original Alpine scene with the TIROL wordmark, and a live mirror of the boot console. No firmware and no firmware GUI: the kernel configures QEMU's `ramfb` device itself through fw_cfg DMA.

![Boot screen, 512 MiB](evidence/screen-clean-512.png)

```sh
kernel/bootscreen/check.sh            # fmt, clippy (host + aarch64), Rust host tests, checker tests, 4 guest builds
kernel/bootscreen/check.sh --qemu     # plus five QEMU cases with screendumps (below)
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, `clippy` and `rustfmt`, plus `readelf` and `python3`. `--qemu` also needs `qemu-system-aarch64` 10 with `virt-8.2` and the `ramfb` device (Debian trixie's `qemu-system-arm` has both). No extra packages: PNG encoding is stdlib `zlib`. Builds go to `build/v01*` (gitignored). After an intentional change to the scene, run `check.sh --qemu <out> --update-golden`, look at the PNG, and commit the new `vectors/expect.json`.

Run it by hand and keep the window:

```sh
cargo build --release --target aarch64-unknown-none-softfloat --manifest-path kernel/bootscreen/Cargo.toml --target-dir build/v01
qemu-system-aarch64 -machine virt-8.2,gic-version=3,virtualization=off,secure=off -cpu max -m 512M \
  -device ramfb -serial stdio -kernel build/v01/aarch64-unknown-none-softfloat/release/tirol-bootscreen
```

## How it uses A01

The harness is A01's kernel with a display added, not a copy of it. `build.rs` links with `kernel/boot/link.ld`, `src/main.rs` includes `kernel/boot/src/entry.S`, and the boot sequence calls `tirol_boot::{parse_virt, is_pl011, supports_16k, plan}` in the same order as `kernel/boot/src/main.rs`. Nothing under `kernel/boot` is modified. The MMU stays off.

1. A01 sequence: `TIROL BOOT`, `EL 1`, DTB and PL011 checks, `RAM_MIB`, `GRANULE_KIB 16`, then `plan()` for `BootInfo`. Console output is kept in a 1 KiB history buffer while there is no screen.
2. fw_cfg at `0x09020000` (virt memory map) must read `QEMU` from the signature item and advertise DMA in `FW_CFG_ID`, or the guest prints `TIROL FAIL FWCFG`. The file directory must list `etc/ramfb` with size 28, or `TIROL FAIL RAMFB`.
3. The framebuffer is 800x600 XRGB8888 (1.83 MiB) at the first 16 KiB-aligned address of `BootInfo.free`; it must fit there or `TIROL FAIL FB_SPACE`.
4. The scene is drawn, the history replayed into the console panel, and from then on every console write goes to both the PL011 and the panel.
5. A 28-byte big-endian `RAMFBCfg` (address, `XR24`, flags 0, width, height, stride 3200) is written to `etc/ramfb` by one fw_cfg DMA write (`TIROL FAIL RAMFB_DMA` on a device error). Then `TIROL DISPLAY RAMFB 800X600` and `TIROL READY`.
6. V01-1 (E07 rung 1): the 16 bytes at A01's input page `0x41000000` are echoed as a v0 T0 block, one launch with status 0 (`qa/demos/expect/boot-screen-proposed.json`):

   ```
   T0 BOOT 14
   T0 START 1
   T0 DATA 1 1 <32 lower-case hex>
   T0 EXIT 1 0
   T0 END
   ```

   The block comes **after** `TIROL READY`, not before it: A08's judge fails `untyped_output` on any non-T0 line after `T0 BOOT` and `extra_after_end` on anything after `T0 END`, so the `TIROL` lines must stay firmware chatter before `T0 BOOT`. Each console write is drawn on the screen before it goes to the PL011, so when a host sees `T0 END` on serial (E07's tap screendumps there) the whole block is already on the screen.

The console panel is a 60x11 grid of the 5x7 font at 2x (from y 386; 11 rows since V01-1, for six `TIROL` lines and the five-line T0 block). Lines longer than 60 wrap; output after row 11 is dropped (no scrolling in v0). Lower case is drawn with the upper-case glyph (so the challenge shows as upper-case hex) and anything without a glyph as a box.

## What `check.py` verifies

It boots each build with `-device ramfb -display none -qmp unix:…` and a fresh random 16-byte challenge loaded at `0x41000000` (QEMU generic loader, as A08's runner does), waits for the terminal serial record (`T0 END`, or `TIROL FAIL`/`PANIC`), runs QMP `screendump` (PPM) and converts it to PNG itself. It does not trust the guest: it has its own geometry and palette, and decodes text from the pixels using only `vectors/font.txt`. Each font cell must be a uniform 2x2 (console) or 10x10 (wordmark) block of exactly the ink or the background colour, with clean gap columns and rows.

- Size is 800x600.
- 13 colour probes: corners, peak snow and flanks, sun, ridge, amber bar, panel.
- The wordmark decodes to `TIROL`, and the SHA-256 of rows 0–369 (everything above the panel) equals the golden in `vectors/expect.json`.
- The decoded console equals the serial transcript line for line (upper-cased), and the transcript equals the expected eleven lines for the RAM size and this boot's challenge.
- The clean PNG is under 200 KiB (it is about 5 KiB).

| Case | Build | Expected | Result |
|---|---|---|---|
| `clean-512` | default | pass | pass |
| `clean-256` | default, 256 MiB | pass, console shows `RAM_MIB 256` | pass |
| `negative-skip-display` | `--features skip-display`: everything drawn, ramfb never configured | fail on the screen | `SIZE: display is 640x480` |
| `negative-wrong-stride` | `--features wrong-stride`: ramfb told stride 3264, drawn at 3200 | fail on the screen | `PROBE: (799,599) is 0x000000` |
| `negative-skip-input` | `--features skip-input`: input page never read, zeros echoed | fail on serial (challenge) | `SERIAL: … T0 DATA 1 1 0000… != … <challenge>` |

Both display negatives print the same healthy serial transcript as the clean build, so only the framebuffer check can catch them; a display negative that fails on serial counts as a bad case. The input negative must fail on serial; the challenge is never all zeros. `test_check.py` also mutates the recorded clean screen 12 ways (crop, blank, sheared stride, colour shift, a changed wordmark letter, one logo pixel, a changed console glyph, a broken font block, ink between console rows, serial and screen disagreeing, serial echoing another challenge than the screen shows, a duplicate font glyph); each must be rejected.

`evidence/` holds one `check.sh --qemu` run (V01-1: on the thread host with QEMU 11.1.2 and Rust 1.90.0; CI repeats it on `debian:trixie-slim` with QEMU 10): the PNGs, serial transcripts, `results.json` (with each boot's challenge), `readelf.txt`, `environment.json` and the check log.

`evidence/e07-selftest/` is an E07 self-check with a scratch ledger, run by the implementer, so it is **not** an evaluator's grade:

```sh
d="python3 -m qa.demos.demo --ledger <scratch>/ledger.jsonl"
T=$($d issue --rung 1 --by v01-1-selftest)
$d capture --ticket $T --out <scratch>/$T --qemu build/v01/aarch64-unknown-none-softfloat/release/tirol-bootscreen \
  --input-addr 0x41000000 --expect-file qa/demos/expect/boot-screen-proposed.json
$d accept <scratch>/$T --ticket $T --grade pending --evaluator ... && $d index
```

Result: `r1-96af1fe7` A08 `pass`, one screen at `T0 END`, accepted `pending` with the challenge echoed (no longer `unbound_challenge`). Negative controls: the `skip-input` build under a new ticket is A08 `wrong_challenge` and `reject missing_screen`; the accepted bundle resubmitted under a later ticket is `reject stale_challenge`.

## Unknowns and limits

- fw_cfg's address is the virt board constant, checked by its signature rather than read from the device tree; A01's DTB parser does not expose other nodes.
- Single vCPU, MMU and caches off. With caches on, the framebuffer would need cleaning to the point of coherency (or a non-cacheable mapping) before QEMU reads it; that belongs with B01's map.
- virtio-gpu is not used; ramfb is enough for a static screen and needs no PCI enumeration.
- The screen is drawn once at boot. There is no refresh, cursor or scrolling.

## References

- QEMU `docs/specs/fw_cfg.rst` (MMIO layout, file directory, DMA interface) and the `ramfb` device's `RAMFBCfg`
- QEMU ARM virt board documentation; QMP `screendump`
- Linux `drm_fourcc.h` definition of `DRM_FORMAT_XRGB8888` (`XR24`)
