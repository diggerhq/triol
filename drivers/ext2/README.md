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
Root and file must each occupy one direct block. Writes preserve length,
padding and metadata, including timestamps. No subdirectories, file growth,
permissions enforcement, general mount, shell integration or crash recovery.
The checks do not detect arbitrary corruption such as cross-linked data
blocks. Never attach real storage to this harness. Persistence here means
survival across clean QEMU power cycles on a file-backed virtual disk.


## File creation

The second scenario starts on a fresh volume. It creates a root file with
a randomized name, allocating one inode and one block. A read-only reboot
verifies all 4096 bytes. The host checks the new file, both existing files
and filesystem consistency. Incorrect free counts and dirty volumes must
be rejected before writes.

Creation supports 1–4096 bytes and requires directory slack. The test uses
a fixed timestamp, root ownership and mode 0600. Parent directory timestamps
are unchanged. The writer flushes a dirty marker, then data and metadata,
then the clean superblock. Host tests inject a timeout at each write and
flush. After an I/O error, discard the image or check it offline. Even a
visible clean header cannot establish durability if the last flush failed.
