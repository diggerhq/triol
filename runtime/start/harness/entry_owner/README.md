# One-task C05 memory entry ownership

From the repository root with the C05 toolchain and fresh output paths:

```sh
probe=runtime/start/harness/entry_owner
python3 -IB "$probe/check.py" /tmp/entry-wire
git fetch origin fe3f3748a11626ccb31a5bbc39399d17de40b3fc
python3 -IB "$probe/check.py" /tmp/entry-client --l04
```

Each run boots the same signed guest in both C05 layouts on two kernels.
The stock kernel rejects the purgeable allocation (exit 46). With
`C05_ENTRY_OWNER=1`, expect `entry passed` and exit 37 after cleanup.
The wire probe checks reply fields directly. The second run compiles
#799's generated MIG and Mach traps with its mach_msg.c and errno.S.
It verifies local text symbols in the signed executable, including
_task_create_identity_token and _mach_memory_entry_ownership. The SDK export path needs a separate run
of client.c with -DL04 linked against that libSystem without these objects.

## Scope

The synchronous -31 path accepts allocation 3801/4800 with zero hint,
ANYWHERE | PURGABLE, one or two 16 KiB pages and one live object.
K02 pre-faults the object and checks the physical walk. EL1 projects
those same frames RW/NX at 0x180000000, outside the ordinary C05 arena.
The guest writes both pages and checks zero fill after final release.
Only 3802/4801 for the whole mapping can remove this projection.

3825/4817 accepts aligned READ or RW shared ranges with null parent.
WebKit 30ac25c3 SharedMemoryCocoa.mm uses the protection mask and
USE_DATA_ADDR. Here the requested permissions are already a subset of RW
and the data displacement is zero. Only a whole object passes 4902.
The destination must be a live typed entry and the owner must be the
allocating task's control port or live identity token. EL1 drops its temporary send right even
on denial and checks the actual K02 object and resident byte balance.
The guest retags graphics to media after unmapping, drops the last right,
checks stale-name rejection and exits with the second allocation live.
Teardown requires zero live objects, data and map frames, and IPC ports.

Controls cover partial, misaligned and out-of-range entries, null and
wrong-kind owners, wrong destination, network tag, flags, bad NDR,
wrong disposition, short receive and preservation of the caller's right.

This profile excludes Unix and child switching. It has no queued delivery,
ownership transfer, -10 fast trap or RETURN_DATA_ADDR mapping.
The calloc-backed IOSurface provider has no eligible entry. Combining
task spaces later requires per-task mappings and Vm::ipc_update around
both receive variants (including errors) and each task destruction.

Wire sources: L04 facts/xnu-l04.json and Apple XNU xnu-12377.121.6
osfmk/mach/memory_entry.defs (SHA-256
27617c3f2057e512b9f1a8331a97b3ea9ab17033c3e83d990f91ef9bb531ebb5).
4902 takes a 56-byte complex request with one COPY_SEND descriptor.
The 36-byte simple reply has ID 5002 and an additional 8-byte trailer.

The caller snapshots its task send urefs via 3223 before and after both
rounds and releases each out-of-line table. It drops only its own uref,
then checks the remaining count (or invalid destination on the last drop).
Two additional s1 boots simulate startup with two existing references
(exit 37) and intentionally leak a copy (detected with exit 91).

## Identity scope

WebKit 30ac25c3 ProcessIdentity.cpp:41 adopts a send right returned by
task_create_identity_token(mach_task_self(), ...). IOSurface.mm:791 passes
that right with tag 4 and options 0 (WTF IOSurfaceSPI.h:116,126).
XNU xnu-12377.121.6 task.defs:563 and task_ident.c:127,167 distinguish
the exact lifetime from the task control right. vm_memory_entry.c:1832
accepts either owner kind. See kernel/mach and kernel/machvm provenance.

The pinned L04 3457 request has a 32-byte header and NDR combined.
The 48-byte 3557 reply carries one send descriptor plus NDR, followed
by the trailer. A short receive fails before minting. Tokens survive
in-flight messages and release on last sender. A stale identity never
names a replacement process. C05 rejects using a token as a task RPC
destination. There is no corpse handling, token-to-control conversion
or child profile. K02 deliberately rejects a foreign owner even if live.

The probe retags a media allocation to graphics via the token and checks
stale use after dropping it. This establishes the ownership prerequisite.
An IOSurface provider still needs to allocate the pixel pages via 4800,
retain a whole 3825 entry, and release both with the surface. Do not
substitute an unrelated charged allocation for the actual pixel storage.
