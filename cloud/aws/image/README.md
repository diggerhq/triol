# EC04 · EC2 AMI build

A raw GPT disk with one FAT32 EFI System Partition holding the AZ02 stub
(`\EFI\BOOT\BOOTAA64.EFI`, the AArch64 removable-media path) and the kernel
(`\TIROL\KERNEL.ELF`, the path the stub loads), plus the scripts that upload it, import
it as an EBS snapshot and register an arm64 UEFI AMI, and delete all of it again.

| File | What |
|---|---|
| `mkimage.py` | `build` / `check`. Pure Python, no host tools: GUIDs and volume id derive from the inputs' SHA-256, timestamps are the FAT epoch, so the same inputs give the same bytes. `check` re-reads an image from its bytes (protective MBR, both GPT headers and CRCs, exactly one ESP, FAT32 BPB, both FATs, chains, the two files) and refuses it unless the stub is PE32+ arm64 (0xaa64, subsystem 10) and the kernel ELF64 AArch64 `ET_EXEC`. |
| `boot.py` | Boots the raw image under QEMU virt + AAVMF from an **NVMe** disk (as EBS appears on Graviton), runs the T0 reference runner and grades with AZ02's grader (`kernel/uefi/check.py`, read-only). Negative control: a blank disk of the same size must not boot. |
| `ami.py` | `create` / `delete` / `verify-clean`. Dry run (prints the `aws` commands) unless `--live`. Everything tagged `tirol=EC04`, S3 objects under `tirol/ec04/`. |
| `test/` | Host tests; `fake_aws.py` is a local fake of the CLI calls (test configuration only). |
| `evidence/` | Output of the last local `check.sh` run. |

## Layout

64 MiB disk, 512-byte sectors. Protective MBR; GPT with 128 entries; ESP at LBA 2048–129023
(62 MiB, type `C12A7328-F81F-11D2-BA4B-00A0C93EC93B`), FAT32 with 512-byte clusters
(124 960 clusters), label `TIROLESP`. EBS rounds the imported snapshot up to 1 GiB.

## Checks

```sh
cloud/aws/image/check.sh          # host + QEMU, ~60 s; evidence in build/ec04-evidence
cloud/aws/image/check.sh --host   # tests, AZ02 build, image twice + cmp, sgdisk/fsck.fat/mtools
```

Needs rustup 1.90.0, python3, `gdisk`, `dosfstools`, `mtools`, and for the boot
`qemu-system-aarch64` (virt-8.2) with AAVMF (Debian `qemu-efi-aarch64`, or `AAVMF_CODE=`).
Never calls AWS.

## AWS (not run; needs the coordinator first)

```sh
python3 -I cloud/aws/image/mkimage.py build --stub BOOTAA64.EFI --kernel KERNEL.ELF \
    --out build/ec04/disk.raw --manifest build/ec04/image.json
python3 -I cloud/aws/image/ami.py create --image build/ec04/disk.raw \
    --manifest build/ec04/image.json --bucket BUCKET            # dry run: prints commands
python3 -I cloud/aws/image/ami.py --live create ...             # real; writes build/ec04/aws-state.json
python3 -I cloud/aws/image/ami.py --live delete --state build/ec04/aws-state.json
python3 -I cloud/aws/image/ami.py --live verify-clean --bucket BUCKET
```

Credentials only from `AWS_DEV_ACCESS_KEY_ID`, `AWS_DEV_SECRET_ACCESS_KEY` (optional
`AWS_DEV_SESSION_TOKEN`, `AWS_DEV_REGION`, default us-east-1), passed only to the `aws`
child; ambient profiles and config files are ignored; refuses under CI. Prerequisites:
an S3 bucket in the region and the `vmimport` service role with read access to it.
`create` checks the image against its manifest before any call and, on any failure,
deletes what it made and runs `verify-clean`. This ticket registers and deletes an AMI;
booting an instance belongs to GEC.

## Stubs and limits

- The kernel in the image is AZ02's `probe` (the only kernel that takes the TIROLUEF
  hand-off today). It prints through QEMU's PL011 at 0x09000000, so on EC2 only the stub's
  pre-ExitBootServices ConOut lines are expected on the serial console; the console from
  SPCR is AZ04's.
- NVMe and ENA drivers (EC02, EC03) are not in the image.
- AZ02's stub build is not reproducible (PE TimeDateStamp and debug directory change every
  build, also with `/Brepro`), so image bytes are reproducible given the same stub bytes,
  not from source. Reported to the coordinator for AZ02.
