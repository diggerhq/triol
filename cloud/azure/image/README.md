# cloud/azure/image: AZ08, Azure custom image (VHD) build

Builds a reproducible fixed-size VHD that Azure can take as an Arm64 Gen2 OS disk, and
scripts its upload as an Azure Compute Gallery image version (and its deletion).

```
vhd.py build --out tirol.vhd [--size 64M] \
    --file EFI/BOOT/BOOTAA64.EFI=<AZ02 stub> --file TIROL/KERNEL.ELF=<kernel>
vhd.py verify tirol.vhd          # the gate azure.sh runs before any upload
azure.sh roundtrip tirol.vhd     # create RG/storage/gallery/image version, record facts, delete
```

## Image layout

- Fixed VHD: raw disk followed by a 512-byte footer (type 2, `conectix`, creator `tirl`,
  timestamp 0, CHS from the VHD spec). Virtual size is a whole number of MiB (default 64 MiB).
- GPT: protective MBR, 128-entry arrays at LBA 2 and at the end, both copies checked.
- One EFI system partition (EF00) from LBA 2048 to the last 1 MiB boundary, FAT32 with
  512-byte clusters, label `TIROL ESP`, files with 8.3 names only, all dates 1980-01-01.
- Reproducible: disk/partition GUIDs, FAT volume id and the VHD unique id come from a
  SHA-256 over the size and the (path, content) list. Host paths, mtimes, modes, TZ, umask and
  `--file` order do not change a byte (check.sh proves it and pins the hash).

`verify` refuses with a named code: `size-not-mib-aligned`, `dynamic-vhd`,
`differencing-vhd`, `bad-footer-checksum`, `no-footer`, `length-mismatch`, `bad-gpt`,
`no-protective-mbr`, `no-esp`, `bad-esp`. `build` also refuses `esp-too-small` (FAT32 needs
65525 clusters, so at least ~34 MiB of ESP) and `bad-path` (non 8.3 or lower-case names).

## Stubs

- **Azure run: not done here.** `azure.sh` has only run against `tools/fakeaz.sh`. The
  positive "az accepts it as an Arm64 Gen2 image version" needs one `azure.sh roundtrip` by
  the coordinator after merge, under the spend rules. That run also confirms Azure takes
  `--features SecurityType=Standard` as "trusted launch off".
- **Kernel on the image.** The guest test uses AZ03's ACPI guest (`kernel/acpi`) as
  `\TIROL\KERNEL.ELF`, the path AZ02's stub opens. The kernel GAZ boots on Azure will
  replace it. `vhd.py --file` takes any kernel.

## Azure script

`azure.sh` signs in with the `AZURE_DEV_*` service principal into a throwaway
`AZURE_CONFIG_DIR` and refuses to run in CI. The client secret never goes on a command
line: `az` expands an `@path` argument to the file's contents, so it goes through a 0600
file that is deleted right after login. The storage key reaches `az` only through
`AZURE_STORAGE_KEY`. Neither is printed. Each
run makes one resource group `tirol-az08-<random>` tagged `tirol=1 tirol-ticket=AZ08` and
puts everything in it: a Standard_LRS storage account, a `vhds` container with the VHD as a
page blob, a gallery, an image definition (Linux, Generalized, V2, Arm64,
SecurityType=Standard) and image version `0.8.0` (one Standard_LRS replica). No VM.

- `roundtrip` records facts to `evidence/azure-<time>.json` (architecture, generation,
  security type, provisioning state, VHD sha256, seconds), prints a ledger line for
  `.coord/ledger.md`, and deletes the group on success, failure or Ctrl-C, then proves
  `az group exists` is `false`.
- `create` keeps the image for a VM test (GAZ) and prints the `delete` command.
- `cleanup` deletes every `tirol-az08-*` group tagged `tirol-ticket=AZ08`.

Cost: two copies of a 64 MiB VHD for a few minutes, well under $0.01.

## Check

```
cloud/azure/image/check.sh
```

Needs python3, rustup 1.90.0 (the script adds `aarch64-unknown-uefi`), qemu-system-aarch64
(`virt-8.2`) with EDK2 aarch64 firmware (`qemu-efi-aarch64`, QEMU's own
`edk2-aarch64-code.fd`, or `AAVMF_CODE=`), qemu-img, sgdisk, fsck.fat and mtools. About a
minute. Steps:

1. Static: py_compile, `bash -n`.
2. Reproducible build: two builds of `tools/inputs.py` placeholders under different dirs,
   mtimes, modes, umask, TZ and argument order are byte-identical and match
   `vectors/az08-v0.json`.
3. Independent readers: `sgdisk -v` finds no problems, `fsck.fat -n` is clean, `mtype`
   reads both files back byte-identical, and `qemu-img`'s own fixed-VHD writer around the
   same disk passes `verify`.
4. Negative controls: unaligned size (from `build` and from a `qemu-img` fixed VHD), a
   `qemu-img` dynamic VHD, a flipped footer byte, a broken backup GPT, a missing footer, a
   too-small ESP and a lower-case path are each refused with their own code.
5. Guest: builds AZ02's stub (`kernel/uefi`, `tirol-uefi-stub`) and AZ03's ACPI guest
   (`kernel/acpi`, `tirol-acpi`), packs them as `EFI/BOOT/BOOTAA64.EFI` and
   `TIROL/KERNEL.ELF` (twice, byte-identical) and boots the VHD on QEMU `virt-8.2` + EDK2
   pflash with `driver=vpc`. The serial log must start with `TIROL UEFI STUB v0`, show the stub
   loading the kernel, pass the stub's RSDP to the kernel (`TIROL ACPI HANDOFF rsdp=…`), have
   no FAIL or PANIC, and end `T0 BOOT 14`, `T0 END`. Control: the same stub on an image
   without the kernel prints `TIROL UEFI STUB FAIL open_kernel …` and never reaches T0 BOOT.
6. `azure.sh` against a fake `az`: all five creates carry the `tirol` tags; the image flags
   are Arm64/V2/Standard and the upload is a page blob; a failed upload still deletes the
   group and proves it gone; a dynamic VHD is refused before any `az` call; `cleanup` only
   touches `tirol-az08-*`; CI is refused; neither the secret nor the storage key reaches the output; the secret reaches `az` only as a
   0600 `@file`, never in its arguments.
