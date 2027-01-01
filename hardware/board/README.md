# H01 hardware/board: real machine and removable boot path

**Status: blocked on hardware.** The machine is selected and the boot path is rehearsed in QEMU, but the acceptance gate (non-destructive removable boot and early console on the named revision) needs the physical laptop, which this project does not have. Buying one costs money and is the coordinator's and owner's decision. Nothing here claims the real-machine gate.

## Selected machine

**MNT Reform 2 with the RCORE RK3588 processor module** (Rockchip RK3588 on a Firefly iCore-3588Q SoM). `select.py` derives this from `candidates.json`. Each rule must be literally true, and an unknown fails the rule.

| Rule | Why it holds (source in `candidates.json`) |
|---|---|
| buyable | sold by MNT Research (model knowledge, to confirm at purchase) |
| public docs | KiCad schematics and sources at source.mnt.re, RK3588 public datasheet/TRM excerpts, mainline U-Boot board support |
| removable boot without internal writes | stock U-Boot on the module eMMC loads `boot.scr` from the SD card. We only read eMMC. |
| recovery path | remove the SD card and the stock system is untouched. RK3588 USB MaskROM is the last resort. |
| debug UART | motherboard header S1 (J18), or USB-C via DIP switch SW4 1+2, 1500000 8N1 |
| 16 KiB granule on every core | Cortex-A76 and Cortex-A55 advertise TGran16 (QEMU models, guest cases below) |

Rejected: ThinkPad X13s and Snapdragon X laptops have no accessible debug UART and closed SoC documentation. Pinebook Pro (RK3399) and the Reform i.MX8MQ module have Cortex-A53/A72 cores without the 16 KiB granule, and the contract forbids a 4 KiB substitute. Apple M-series machines need a stub partition written to the internal SSD and fall under the Apple material rules.

## Hardware map (RK3588 module, to be confirmed on the named revision)

| Item | Value | Tirol consequence |
|---|---|---|
| Firmware | BootROM, then Rockchip TPL (closed DDR init blob), SPL, TF-A BL31, U-Boot proper on eMMC | We reuse what ships and redistribute none of it. Tirol enters at EL2 or EL1 via `booti` with the Linux arm64 boot protocol. |
| Description | flattened device tree from U-Boot (`${fdtcontroladdr}`). ACPI only through third-party edk2-rk3588, which is not used. | DT only. This matches A01, which already parses a DT. |
| Interrupts | GICv3 (GIC-600), PSCI via TF-A | matches the QEMU profile `gic-version=3` |
| Console | UART2, DW APB 16550-compatible at `0xfeb50000`, reg-shift 2, 32-bit access, baud set by firmware | **differs from A01**, which hard-codes a PL011 at `0x09000000` and checks PrimeCell IDs |
| Storage | eMMC (internal), NVMe on PCIe (internal), SD slot (removable) | only the SD card is ever read by Tirol. There are no storage drivers in scope. |
| Input | internal keyboard and trackball are USB HID | requires an xHCI/DWC3 driver later (H02), not needed for the console |
| RAM | > 4 GiB, several banks, with holes | A01's single-bank assumption must be generalised |

## Boot path

```
BootROM -> eMMC TPL/SPL/BL31/U-Boot (stock, read-only use)
        -> U-Boot reads SD:/boot.scr
        -> load SD:/tirol/probe.bin (later: the Tirol kernel Image)
        -> booti <addr> - ${fdtcontroladdr}     x0 = DTB, MMU off, EL2 or EL1
```

The image is a flat position-independent binary with the 64-byte arm64 Linux Image header (`flags=0x8`, load anywhere 2 MiB aligned). The same file boots with `qemu -kernel`, U-Boot `booti` and, later, a UEFI loader. `probe/probe.S` is the first payload. It prints EL, MIDR, MMFR0, PFR0, TGran16, DTB magic and size, and a granule verdict, then parks. It touches no storage, no MMU and no firmware services.

## Rehearsal in QEMU (what `check.sh` runs)

QEMU virt with Debian's U-Boot `qemu_arm64` as firmware. The removable medium is a **read-only** USB mass-storage disk (MBR + FAT) holding `boot.scr` and the probe. A separate writable virtio "internal" disk holds a decoy `boot.scr` that prints `H01 WRONG_MEDIA`. Its SHA-256 is compared before and after every boot.

| Case | Expected | Proves |
|---|---|---|
| `removable-a76` | pass, part `0xd0b`, 16 KiB supported | the full path on the RK3588 big-core model |
| `removable-a55` | pass, part `0xd05`, 16 KiB supported | the little-core model |
| `removable-a53` | pass, 16 KiB **unsupported** | the probe detects a machine that fails the profile |
| `bad-image` | `WRONG_MEDIA` plus U-Boot's `Bad Linux ARM64 Image magic` | a broken image is refused, and firmware then falls through to the internal OS (see operator rule 3) |
| `no-media` | `WRONG_MEDIA` | the check sees a boot from the wrong medium |
| `internal-write` | `INTERNAL_WRITTEN` | a script that writes one internal block is caught by the hash check |

`check.py unit` runs 16 transcript mutations (`vectors/transcripts.json`: truncation, extras after END, CRLF, reordering, forged verdict, TGran16/MMFR0 mismatch and others) plus script and image header controls. `select.py --selftest` checks that each rule can reject the winner and that a second qualifying machine is an error.

```sh
sh hardware/board/check.sh [OUTDIR]          # CI: apt u-boot-qemu mtools (plus repo base image)
H01_HOST_ONLY=1 sh hardware/board/check.sh   # host checks only, exits 3 (never a pass)
python3 hardware/board/check.py media OUT    # RK3588 SD image for the owner session
```

## Owner-run hardware session (when a machine exists)

1. Connect a 3.3 V USB-UART to S1 (J18): TXD pin 1, RXD pin 2, GND pin 3. Use `tio -b 1500000 /dev/ttyUSB0` and log everything.
2. Write `h01-rk3588-removable.img` to an SD card **on another computer**. Insert it and power on.
3. Interrupt U-Boot autoboot. Run `printenv boot_targets`, `mmc list` and `mmc info`, then `load mmc <sd>:1 ${scriptaddr} boot.scr; source ${scriptaddr}`. This makes no assumption about boot order, and a failed load stops at the prompt instead of falling through to the internal OS.
4. Forbidden: `saveenv`, `env save`, `mmc write`, `mmc erase`, `nvme write`, `fatwrite` to eMMC or NVMe, `reform-flash-uboot emmc`, `rkdeveloptool` writes, and any `ums`/`fastboot` export of internal storage.
5. Pass: the serial log parses with `check.py parse`, `TGRAN16` is non-zero, and MIDR shows implementer `0x41` with part `0xd0b` or `0xd05`. Record the module revision, U-Boot version string and sha256 of the log.
6. Recovery: power off and remove the SD card, and the stock system boots unchanged. MaskROM plus `rkdeveloptool` is only for an unrelated eMMC failure and is out of scope for this ticket.

## Vendor firmware and redistribution

Tirol ships no vendor firmware. The path relies on what is already on the module's eMMC. For reference: the Rockchip TPL DDR init and (historically) BL31 are binary-only blobs from `rockchip-linux/rkbin` under Rockchip's binary licence. Mainline TF-A has RK3588 BL31 source. U-Boot is GPL-2.0 and is not copied here. MNT hardware sources are published at source.mnt.re. Their licence was not verified in this thread. Nothing here is legal clearance.

## Known unknowns

- `boot_targets` and mmc aliases of the shipped eMMC U-Boot: whether it prefers SD. Rule 3 avoids the question.
- Exact module revision for sale in 2027 and whether a newer U-Boot build is already on eMMC.
- Which core the BootROM releases first (probably an A55), and whether U-Boot enters at EL2 on this build. The probe reports both.
- Real silicon ID register values. The QEMU models are models.
- Whether mainline U-Boot's SD boot bug on this board (2026) affects stock firmware. It should not, because we do not replace firmware.

## Proposed children (separate paths; coordinator decides)

- **H01a console abstraction** (kernel/boot owner or new `kernel/console`): DW-8250 driver selected from the DT `stdout-path`, replacing A01's fixed PL011 check.
- **H01b Linux arm64 Image entry for the kernel** (A01 owner): accept x0 = DTB anywhere, EL2 to EL1 drop, multi-bank RAM with holes.
- **H01c hardware purchase** (owner decision): one MNT Reform 2 + RCORE RK3588 and a 3.3 V USB-UART. Required before this gate can pass.
