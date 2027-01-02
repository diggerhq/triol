# K09 file policy (host component)

Run `kernel/sandbox/check.sh` on Linux. The two Rust integration tests in
`tests/inheritance.rs` specify the vectors and expected Darwin errors.
They use K05's in-memory volume, F01 descriptors, K08's synthetic signed
Mach-O builder and K08 enforced preflight. No guest or SDK is required.

A kernel caller creates a root task, installs a typed file restriction
once and uses the task for open, read, pread and write. These calls check
before lookup, creation, truncation, offset changes and buffer copies.
Close and exit still release references. A fork copies the restriction and
shares F01 open file descriptions. An exec checks the image before closing
CLOEXEC descriptors. Neither a valid signature nor a new PID version grants
permissions. The caller owns task lifetime, serialization, the same VFS for
all operations and any post-exec image mapping checks.

Host observations on Linux (rustc 1.99.1)
- Parent and child return EPERM, including on an already open file. A sibling
  forked before installation reads the original bytes at the original offset.
  A separate K05 process verifies creation failed and case folding still works.
- A damaged K08 image leaves descriptors intact. Valid exec closes only the
  flagged descriptor and keeps restrictions through another fork.
- In scratch copies, clearing policy during fork failed both tests. Clearing
  it after successful exec failed the signed exec test.

## Integration boundary

This isolated task owns an F01 Proc. K05 is used by the test's independent
observer. No C05 call, K05 DProc, scheduler or guest can install this policy.
No entitlement grants, containers, path exceptions, mappings, networking,
Mach rights, powerbox tokens or SBPL are implemented. This does not satisfy
K09 acceptance. Keep sandbox_apply terminal until all entry points enforce
the selected policy. Do not translate arbitrary profile bytes into this enum.

## Why the slow initializer also needs enforcement

The pinned [WebKit caller](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebKit/Shared/mac/AuxiliaryProcessMac.mm#L394-L405)
can fail to prepare a cache directory before compiling. Its
[fallback](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebKit/Shared/mac/AuxiliaryProcessMac.mm#L543-L558)
calls sandbox_init_with_parameters. The pinned
[libSystem build](https://github.com/darlinghq/darling-Libsystem/blob/1b0507057a4d0fc820a55be0f2274589aa67be22/CMakeLists.txt#L71-L87)
reexports [libsystem_sandbox](https://github.com/darlinghq/darling/blob/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/sandbox/CMakeLists.txt#L3-L6).
Its [initializer](https://github.com/darlinghq/darling/blob/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/sandbox/sandbox.c#L322-L330)
records status and returns success without enforcing policy. The separate
libsandbox link cannot establish enforcement. The
[#806 inventory](https://github.com/diggerhq/triol/blob/a1663f3a77098d743c3018a2f3115efebce57b29/research/cocotron-appkit/link/ui_draw/images.json#L502-L506)
lists the system image (aad0700d) alongside libSystem (07ec9871).
This is source and inventory evidence. The final WebKit bind was not inspected.
