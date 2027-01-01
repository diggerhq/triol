# X02: window protocol for AppKit

Ticket X02 owns `desktop/wayland-client/`. It contains:

- the libwayland client (MIT, 1.24.0) built as a Mach-O arm64 dylib;
- `tirol-window-v1`, an original Wayland extension for macOS window semantics: levels, the global menu bar, sheets attached to parents, fullscreen, window server numbers for CGWindowList, and the activation policy;
- `libtirol-window`, its client library.

This is an engineering artefact. It does not grant the ticket.

## Layout

| Path | What |
|---|---|
| `protocol/tirol-window-v1.xml` | The protocol. Stacking rule, coordinates and the unsupported-request contract are in its description. |
| `model/stacking.py` | Executable reference for the stacking, key/main, menu-bar and activation rules. |
| `src/tirol-window-client.{h,c}` | `libtirol-window`: converts AppKit coordinates (bottom-left) to the top-left compositor frame, and emits T0 records. |
| `darwin/` | Darwin port pieces for libwayland. `wayland-os-darwin.c` replaces `wayland-os.c`: it uses no `SOCK_CLOEXEC` or `MSG_CMSG_CLOEXEC`, and server-only calls trap as T0 UNSUPPORTED. `wl-darwin-compat.h` maps `ppoll` to `poll` and handles `MSG_NOSIGNAL` (`SO_NOSIGPIPE` is used instead). `minffi.c` plus `include/ffi.h` are a mini libffi that implements the Darwin arm64 packed stack-argument rule. |
| `third_party/wayland`, `third_party/wayland-protocols` | I01 imports, pinned by commit, with NOTICE, SPDX.json and PROVENANCE.json. Specs are in `import/`. Do not edit. |
| `tests/stub_compositor.py` | **Stub for X01** (PR #68, not on main). A Python Wayland server implementing wl_compositor/wl_shm/xdg_wm_base and tirol-window-v1 on the model. `--ignore-levels` is the negative-control compositor. |
| `tests/probe.c` | Test client: one wl_display per app, driven by a line script that mirrors an AppKit test app's window calls. |
| `tests/stubs/darwin-sdk/` | **Stand-in for L05** (PR #229, not on main). Original minimal Darwin headers and a libSystem symbol list (the `.tbd` is generated at build time). Values are in `vectors/darwin-facts.json`. |
| `tests/minffi_test.c` | Calls listener-shaped functions through mini-ffi and checks every argument. |
| `tools/` | Build, lowering to probe lines, capture to E03 AX, invariant checker, and Mach-O, ABI and constants checks. |
| `vectors/` | Scripts (`appkit-windows.json`, `unsupported.json`); hand-written AppKit facts (`*.expect.json`); expected AX trees (`expected/`, model output); the Mach-O import vector; Darwin facts. |

## Run

Requirements: cc, python3, pkg-config with expat and libffi (host variant), and clang 19 plus ld64.lld for the Mach-O part. No network, Mac or cloud.

```sh
desktop/wayland-client/check.sh             # everything; ends "X02 CHECK PASS"
X02_SKIP_MACHO=1 desktop/wayland-client/check.sh   # host only
CLANG=/path/clang CLANG_RESOURCE_DIR=/path/lib/clang/19 desktop/wayland-client/check.sh
```

Build products go to `$X02_OUT` (default `$TMPDIR/x02-build`) and logs to `$X02_RUN` (default `$TMPDIR/x02-run`). Nothing is written into the tree.

## What check.sh proves

- **Positive.** The AppKit window script, with 3 apps and checkpoints c1 to c8, runs over real libwayland to the stub compositor. It covers a floating panel, a sheet, fullscreen, a status item, the menu bar handing over, the activation policy and a hide. It runs twice: once with upstream wayland-os plus libffi, and once with the Darwin port pieces on the host. Each capture:
  - satisfies the model-independent invariants;
  - satisfies the hand-written AppKit facts;
  - equals the expected AX trees under E03 `axdiff`;
  - emits no T0 records.
- **Negative controls.**
  - A compositor that ignores levels draws the floating panel below the document window. It fails the stacking check, and axdiff fails too.
  - A mini-ffi mutant with 8-byte stack slots fails the Darwin ABI check.
  - A stand-in header with the Linux `O_CLOEXEC` value fails the constants check.
- **Unsupported.** `set_collection_behavior` (Spaces) gives exactly `T0 UNSUPPORTED <launch> x02_set_collection_behavior`, and the rest of the state stays correct.
- **Mach-O.** libwayland-client.0.dylib, libtirol-window.dylib and the probe are Mach-O 64-bit arm64 with the expected dylibs and imports. Each import resolves to the libSystem stand-in or an X02 dylib. The 84 `wl_` exports equal upstream's. The mini-ffi stack offsets equal clang's for `arm64-apple-macos11` on every stack-spilling signature, and differ from AAPCS64.
- **I01.** `imports.py check` passes for both imports.

## Claim boundary

Not proven:

- No Mac-built AppKit app has run. The probe is a C client that mirrors the app's window calls.
- The Mach-O probe has not executed: there is no Darwin or dyld here, and the guest has no AF_UNIX or dyld yet.
- No reference profile from a real Mac (E02).
- The expected AX trees are the model's output. The independent evidence is the hand-written facts plus the invariants.
- Darwin constants are public facts that have not been confirmed against a Mac or L05.
- With `MSG_NOSIGNAL` 0, SIGPIPE is suppressed only on sockets libwayland creates. A fd passed in through `WAYLAND_SOCKET` would need `SO_NOSIGPIPE` set by its creator.
- Between `recvmsg` and `fcntl` there is a window where received fds are not yet close-on-exec.
