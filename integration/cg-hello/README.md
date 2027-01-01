# Q03-3 · Hello, Tirol in wl_shm

Claimed on `worker/Q03-3` under [the brief](../../first-wave/next/Q03-3.md).
**Guest blocked before main.** A zero exit from `integration/cg-hello/check.sh`
requires the C06 baseline, both expected guest failures and all host checks.
The script prints a temporary directory containing the Mach-O images, full
T0 JSON, PPM captures and map logs. See [recorded results](evidence.txt).

Run from the repository root on x86-64 Linux with Rust 1.90.0 and
aarch64-unknown-none-softfloat, Clang/LLVM/lld 19+, QEMU virt-8.2 TCG,
build-essential, pkg-config, git, curl, dpkg, python3-pil and development
packages for expat, libffi, HarfBuzz, FreeType and ICU. Missing Git objects
are fetched by SHA. No SDK, checked-in binaries or reference updates.

## First stop

The verifier changes only the temporary C06 c06prog after the normal run.
A12 rejects LC_RPATH in runtime/plan/src/macho.rs (L02 path integration).
With an absolute Wayland install name, the same client objects reach
MISSING_DYLIB. C06's fixed store in integration/dynamic/kernel/src/guest.rs
lacks the frameworks and Wayland. The fault does not identify which library.
No guest transport, font lookup, drawing, close or readback is established.

## Host check

The same client draws a CTLine at (48,64) in a 640×160 caller-owned bitmap,
then writes those bytes once to the unlinked pool file before handing off
its fd. ARGB8888 on little endian is premultiplied BGRA. X01 reads the
surface at scale 1 to avoid clipping. Compare the entire 800×600 frame
including the background against Q03-2's opaque golden at (32,24), exactly.
The grayscale golden cannot detect red/blue reversal. For a second drawing
use blue ink and derive its expectation from the golden's coverage. Swap
R/B before publication and require both a difference above 16/255 and the
exact red result. The host checks disconnect after sync, not a close event.

## Inputs and temporary interfaces

Apache-2.0 adaptation of X02-1 b0e9928511596e5aae3ae2fb4943a3e9d07d453a
(client, capture and C06 harness) and Q03-2 3d3402d4bee19b661f337415da963e09712dfe00
(drawing recipe, font checks and frozen PNG). check.sh pins Tirol Q01, Q03
and X02, builds MIT Wayland locally and verifies Debian DejaVu Sans 2.37-8
(Bitstream Vera terms with public-domain changes). No fonts redistributed.

- Q01 lacks text getters and traps on SetTextPosition. tests/position.c
  wraps the setter for one host context and supplies the missing getters.
- Q03's test CF and the CFBase include bridge await R03/N02. Host shaping
  libraries stand in for I01/R04.
- X02 uses L05 stand-in headers and test libSystem declarations. Pending
  L15-4, tests/tbd.py adds snprintf, unlink and dyld_stub_binder to C04's
  llvm-nm surface and declares only the needed R03/Q01/Q03 framework
  imports. These are link-only. No fake dylib is installed in C06.
