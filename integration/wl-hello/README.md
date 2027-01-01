# X02-1 · Wayland hello

Run from the repository root on Linux with Rust 1.90.0 and the
aarch64-unknown-none-softfloat target, cc, clang/LLVM/lld 19+, pkg-config,
expat and libffi development files, Python 3 and QEMU aarch64 with virt-8.2.
In shallow clones first fetch X02's pinned object.

```sh
git fetch origin ab0e02c8508f76c1426bf21b051b082c0154f9ea
integration/wl-hello/check.sh
```

Exit zero means the host oracle and C06 baseline passed and both guest
refusals reproduced. **Guest window blocked.** The script prints the temporary
artifact directory. It contains the two executables, X02 build, PPM captures,
compositor logs and raw T0 JSON records. See [evidence](evidence.txt) for one run.

The same C source uses X02's pinned Wayland 1.24.0 and scanner-generated
stable xdg-shell bindings. It binds v1, acknowledges configure, shares a
single unlinked regular file via wl_shm and waits for xdg_toplevel.close.
The client writes the pixels before handing over the fd. Only the server
needs to map it. X01's Linux adapter has no close command, so the test
checks server disconnect (exit 8). Close (exit 0) remains unexercised.

After a display sync, readback.py checks every byte of X01's PPM and counts
maps. The oracle derives scaled RGB rows from logical coordinates without
reading the client's buffer. The skip case omits both commits and must show
only the background. The stride case advertises an extra pixel per row,
with enough trailing zeros to make the pool valid. Its entire shifted frame
must match the alternate prediction and differ from the clean frame.

## Guest boundary

The harness builds C06's fixtures outside the tree, runs its normal T0 check,
then replaces only the temporary c06prog input. It keeps the original success
sequence so the runner records guest failures. A12 rejects LC_RPATH in
runtime/plan/src/macho.rs before main. L02 needs to integrate L02-2 path
resolution. Relinking the same objects with an absolute dependency reaches
MISSING_DYLIB. C06's store in integration/dynamic/kernel/src/guest.rs
has fixed entries for the program, libSystem, libc06 and dyld. It cannot
publish libwayland yet. X01's separate guest connects an internal script to
the server. No guest socket, descriptor transfer, mmap or scanout was tested.

## Inputs and stubs

Original Apache-2.0 client and tests. X02 PR 273 provides MIT Wayland sources,
protocol XML, generated bindings, Darwin port and its L05 test headers and
link-only libSystem declarations. No imported sources or binaries committed.
Until L15-4, tests/tbd.py uses llvm-nm on C06's real C04 provider, plus only
three X02 test declarations absent here (snprintf, unlink, dyld_stub_binder).
These require real libc and loader support before execution. No Apple SDK.
