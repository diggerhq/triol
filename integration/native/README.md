# C07 private loader regression

**Blocked before main.** On f36c0d7, the unchanged C01 executable for
`empty-no-args` failed to bind `___chkstk_darwin` in
`/usr/lib/libSystem.B.dylib`. C04-1 moved the first refusal to
`___stack_chk_fail`. C04-2 then exposed `___stderrp`. C04-3 exposed
`___udivti3`. L08-1 exposed `_abort`. F06-1 exposed `_close`. F01-1 exposed
`_strcmp`. With L05-1 all 24 imports resolve. C03 initially refused `LC_UUID` (command 27).
C03-1 exposed `LC_SOURCE_VERSION` (command 42). With C03-2 the first
refusal is `LC_CODE_SIGNATURE` (command 29). Both non-overlapping layouts gave that same
first refusal on two QEMU 11.1.2 TCG boots. No probe syscall ran. Binding alone does not establish runtime behavior.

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
`___stack_chk_guard` and `___stack_chk_fail`. C04-3 supplies `___stderrp`, `___stdoutp`,
`_fflush`, `_fprintf`, `_fputs`, `_fwrite`, `_printf` and `_putchar`.
L08-1 supplies `___udivti3`. F06-1 supplies `_abort`. F01-1 supplies `_open`,
`_read` and `_close`. L05-1 supplies `_strcmp`, `_strerror`, `_strlen`,
`_strtol` and `_strtoul`. The loader refuses unsupported command IDs before checking
metadata ranges. This replay therefore does not establish that the frozen
image passes those range checks. Keep the plan intact. Signed execution
requires K08 enforcement with valid and altered fixtures. Do not discard
the signature command or modify the frozen executable.

Before C04-2, the proposed E04 inventory assigned three of the 20 gaps to
L04 and 17 to L05. C04-2, C04-3, L08-1 and F06-1 supply twelve of those 17.
F01-1 supplies all three file calls in the C04 install name. Reconcile
those exports with L04 before linking both providers.

### C04-3 output scope

The first stream refusal on 67ddcdf was `___stderrp`. C04-3
groups the other seven stream imports with it because they share the stream
objects and calling convention. The adapter must support the frozen caller's
signed and unsigned decimal, string, size and zero-padded hexadecimal formats
(`%d`, `%lu`, `%s`, `%zu`, `%zd`, `%02x`, `%08x`). Check the long-output
case with binary writes and an incomplete final block. The split case uses
raw writes and by itself cannot establish stdio routing. L05 retains general
FILE compatibility and I04 still owns the library choice.
