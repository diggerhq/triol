# ext2 persistence probe

Run `drivers/ext2/check.sh` on Linux with the repository Rust toolchain,
QEMU system AArch64, Python 3 and e2fsprogs. The script creates its own
temporary 8 MiB raw image. No root privileges or host mounts are needed.

1. The host creates a clean ext2 volume with two files and a fresh challenge.
2. The standalone EL1 guest finds `/test.txt` by walking the root directory,
   reads the challenge, changes the prefix and reverses the challenge bytes,
   overwrites the same file and issues a VirtIO flush before powering off.
3. A fresh QEMU process attaches the same image read-only. The guest reads
   the transformed bytes and checks that writes are refused.
4. The host checks the complete image against the expected byte change,
   reads the file with debugfs and runs e2fsck in read-only mode. Each
   negative boot uses a damaged copy and must leave every byte untouched.

This uses [Tirol F09](../virtio/README.md) for BlockIo, VirtIO MMIO, entry
assembly and linker layout. The guest harness follows F09's single-CPU,
identity-mapped setup. Format reference: [ext2 disk structures](https://www.nongnu.org/ext2-doc/ext2.html).
Thanks to [e2fsprogs](https://e2fsprogs.sourceforge.net/) for the independent
formatter, reader and consistency checker.

## Scope

Use only with trusted, disposable images under exclusive control. The probe
supports one block group, 4096-byte blocks, 256-byte inodes, the filetype
feature alone and the contiguous metadata layout created by this test.
Root occupies one block. Regular files occupy zero to eight direct blocks.
The original overwrite API preserves length, padding and metadata,
including timestamps. No subdirectories, sparse files, indirect blocks,
permissions enforcement, general mount, shell integration or crash recovery.
The checks do not detect arbitrary corruption such as cross-linked data
blocks. Never attach real storage to this harness. Persistence here means
survival across clean QEMU power cycles on a file-backed virtual disk.


## File creation and replacement

The second scenario starts on a fresh volume. It creates a root file with
a randomized name, allocating one inode and eight blocks. Read-only boots
verify the same inode at 32768, 4097, 4096, 0, 17 and 32767 bytes. The host
checks the new file, both existing files and filesystem consistency at each
size. Invalid pointers, incorrect free counts and dirty volumes must be
rejected before writes. Host tests also cover fragmented allocation and
a failed reservation on a nearly full disk.

Use `load_file` with a `MAX_FILE` (32 KiB) buffer to read a file of unknown
length. It returns the number of bytes copied. A short buffer is rejected
without changing it. `create_file` requires a new name and directory slack.
`replace_file` requires an existing regular file and updates its contents,
size, mtime and ctime. Both accept 0–32768 bytes. Empty files have no block.
Shrinking releases trailing blocks without securely erasing them. Each
replacement zero-pads the final partial block. Writes are not atomic.

The test uses
a fixed timestamp, root ownership and mode 0600. Parent directory timestamps
are unchanged. The writer flushes a dirty marker, then data and metadata,
then the clean superblock. Host tests inject a timeout at each write and
flush. After an I/O error, discard the image or check it offline. Even a
visible clean header cannot establish durability if the last flush failed.

## Boot transport for QEMU virt

The standalone `tirol-virt-disk` crate under `virt-disk/` exposes
`unsafe { tirol_virt_disk::take() }` for a single boot-time caller.
The returned `Disk` implements F09 BlockIo. Pass a mutable borrow to
`tirol_ext2::Ext2::open` to check the layout and obtain a RootFiles driver.
The guest checks a second claim is refused even after failed discovery.
Never retry or hotplug during a boot.

Map 0x0a000000 through 0x0a003fff as kernel-only device memory before
calling with the MMU enabled. Keep that range reserved in all address
spaces. The UART mapping alone does not cover it. The DMA area lives in
kernel static storage and requires an identity mapping and coherent RAM.
Use a single boot CPU and exclusively owned slots. The probe runs with
the MMU off and a 256 KiB stack. This does not test the shell's mappings.

Use one disposable virtio-blk-device with virtio-mmio.force-legacy=false.
No disk, two disks and a legacy transport are tested in separate boots.
Writable devices must negotiate flush support. The missing-feature case
is checked on the host because QEMU can still offer flush with caching off.

The built-in driver validates one 4096-byte root directory before delivering
any names to `RootFiles::for_each_file`. It checks duplicate names, both
dot records, allocated inodes and regular file layout. It skips directories
after checking inode type and deletion time, without reading their contents.
Other live entry types are unsupported and fail enumeration. The scratch
list holds at most 341 records, the maximum number of 12-byte live entries
in one block. No heap or recursion is required.
