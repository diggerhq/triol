# Built-in filesystem interface

`tirol-fs-api` defines a Rust interface for statically linked filesystem
drivers. It depends on neither the VFS nor a block transport. The first
implementation is [Ext2](../ext2/src/driver.rs). Run
`drivers/ext2/check.sh` for host tests and ARM64 QEMU round trips.

## Current boundary

The caller provides exclusive access to an already selected device.
The ext2 adapter checks layout at open and again on each operation.
A caller can hold a borrowed `&mut dyn RootFiles` and use `load` and
`store` without knowing about sectors, inodes or VirtIO. The driver
advertises a maximum whole-file size and a read-only flag. It still
enforces both on each write. The ext2 implementation accepts only trusted
disposable images. Treat an I/O error as a reason to take the volume offline.

The interface covers regular files in the root directory. It does not
mount volumes, resolve paths, expose raw device handles to applications,
implement descriptors, or route shell calls. A VFS caller must handle
path traversal, permissions, offsets and serialization of read-modify-write
operations. File creation and replacement are distinct to preserve exclusive
creation. There is no multi-operation transaction or crash recovery.

## Future user-space drivers

Keep boot-critical drivers linked in. For optional drivers, the kernel can
implement a proxy behind the same operations. A process boundary requires a
versioned message protocol with copied names, bounded buffers, request IDs
and per-volume access rights. Never transmit Rust trait objects or pointers.
The kernel must validate every reply, limit outstanding requests and return
an I/O error on timeout or process death. After an interrupted write,
require recovery before remounting. Test driver failure while another
volume remains usable before claiming isolation. This crate provides no
process isolation, extension loader or FSKit compatibility.

`for_each_file` lists regular files in the root, including empty files.
Copy each name into caller-owned storage before returning from the callback.
A caller with no free slots can return `Error::NoSpace` to stop the scan.
Discard staged names on any failure. After success, call `load` in a second
pass, keeping exclusive access throughout.
