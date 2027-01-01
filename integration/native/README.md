# C07 private loader regression

**Blocked before main.** On f36c0d7, the unchanged C01 executable for
`empty-no-args` failed to bind `___chkstk_darwin` in
`/usr/lib/libSystem.B.dylib`. Both non-overlapping layouts gave that same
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

The 24 external names agree with C01's recorded bind facts. C04 supplies
`___error`, `__exit` and `_write`. The remaining 21 split as follows.

| Owner | Imports absent from C04 | Evidence and next step |
|---|---|---|
| C04-1 / L05 | `___chkstk_darwin` | First observed blocker. Implement the Darwin arm64 stack probe in the guest libSystem provider. Check calling convention, preservation, accessible multi-page stack and guard-page fault. A no-op must fail the guard test. Rerun both private layouts with the original bytes. |
| L04 / F01 | `_read`, `_close`, `_open` | L04 generates the first two in a separate dylib. It exports `___open` instead of `_open`. Check wrapper semantics, binding and file operations. |
| L05 / L08 | `___udivti3` | Compiler runtime builtin needs the public libSystem binding. |
| L05 | `___stack_chk_guard`, `___stack_chk_fail`, `_abort` | Stack protection and termination. |
| L05 | `___stderrp`, `___stdoutp`, `_fflush`, `_fprintf`, `_fputs`, `_fwrite`, `_printf`, `_putchar` | Darwin stdio data and functions. |
| L05 | `_strcmp`, `_strerror`, `_strlen`, `_strtol`, `_strtoul` | String and conversion functions. |

The proposed E04 inventory assigns the three file calls to L04 and the
remaining 18 to L05. L08 owns compiler runtime support. Generating an
export in L04 does not automatically expose it through C04's install name.
