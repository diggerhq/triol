# C07 private loader regression

**Blocked before main.** On f36c0d7, the unchanged C01 executable for
`empty-no-args` failed to bind `___chkstk_darwin` in
`/usr/lib/libSystem.B.dylib`. C04-1 moved the first refusal to
`___stack_chk_fail`. With the protected provider it is now `___stderrp`. Both non-overlapping layouts gave that same
first refusal on two QEMU 11.1.2 TCG boots. No probe syscall ran. The other
imports below are static observations only.

Run locally with the C06 toolchain, Rust 1.90.0 and a private copy of the
[manifest-pinned probe](../../fixtures/native/manifest.json).

```sh
python3 integration/native/reproduce.py "$C01_PROBE"
```

The script uses the current committed HEAD. It checks the probe digest,
runs the original C06 diagnostic first, then embeds the unchanged bytes in
a private temporary build with argv `["probe"]` and empty environment.
Do not upload that executable, its derived ELF or logs to CI or Git.

The first C06 slide set puts the Mac probe and libSystem at overlapping
addresses. Launch 1 moves libSystem to 0x240000000. Launch 2 uses C06 set B.
Launch 3 omits libSystem and must fail with MISSING_DYLIB. Launch 4 keeps
the old collision and must fail with IMAGE_OVERLAP. Both boots must finish
with CLEAN 0 0. A successful reproduction means the blocker persists.
When the first refusal changes, verify the next result privately before
updating this test. C07 still requires all frozen cases and a Mac comparison.

## Provider handoff

The 24 external names agree with C01's recorded bind facts. The protected C04
build supplies `___error`, `__exit`, `_write`, `___chkstk_darwin`,
`___stack_chk_guard` and `___stack_chk_fail`. The remaining 18 split as follows.

| Owner | Imports absent from C04 | Evidence and next step |
|---|---|---|
| L04 / F01 | `_read`, `_close`, `_open` | L04 generates the first two in a separate dylib. It exports `___open` instead of `_open`. Check wrapper semantics, binding and file operations. |
| L05 / L08 | `___udivti3` | Compiler runtime builtin needs the public libSystem binding. |
| L05 | `_abort` | General libc termination semantics remain with L05. |
| C04-3 | `___stderrp`, `___stdoutp`, `_fflush`, `_fprintf`, `_fputs`, `_fwrite`, `_printf`, `_putchar` | First observed blocker is `___stderrp`. Verify Darwin stdio data and functions. |
| L05 | `_strcmp`, `_strerror`, `_strlen`, `_strtol`, `_strtoul` | String and conversion functions. |

Before C04-2, the proposed E04 inventory assigned three of the 20 gaps to
L04 and 17 to L05. The protected provider now supplies two of those 17.
Of the 18 remaining gaps, three are file calls and 15 are in the original
L05 group, including the compiler builtin shared with L08. L04 exports
still need to be exposed through C04's install name.

### C04-3 output scope

Only `___stderrp` has been observed as the current loader refusal. C04-3
groups the other seven stream imports with it because they share the stream
objects and calling convention. The adapter must support the frozen caller's
signed and unsigned decimal, string, size and zero-padded hexadecimal formats
(`%d`, `%lu`, `%s`, `%zu`, `%zd`, `%02x`, `%08x`). Check the long-output
case with binary writes and an incomplete final block. The split case uses
raw writes and by itself cannot establish stdio routing. L05 retains general
FILE compatibility and I04 still owns the library choice.
