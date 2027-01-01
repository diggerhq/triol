# desktop/compositor (X01)

Guest Wayland compositor for Tirol: CPU composition, damage tracking, output scale 2.
The compositor core and protocol server run on the host against a real libwayland client,
and as a bare-metal QEMU guest. The guest scans out to V01's ramfb or to M01's virtio-gpu
and sends only the damaged rectangles to the host.

## Check

```sh
desktop/compositor/check.sh [--qemu] [OUT_DIR]   # default build/x01-evidence
```

`--qemu` adds the guest cases and needs `qemu-system-aarch64` 10 with `virt-8.2`, `ramfb` and `virtio-gpu-device`.

Needs Rust 1.90.0 (clippy, rustfmt, target `aarch64-unknown-none-softfloat`), a C compiler,
`libwayland-dev`, `wayland-protocols`, `pkg-config` and python3. The script runs these steps:

1. fmt, clippy (host, plus the no_std lib for the guest target), `cargo test` (14 tests, plus the script test under `drop-damage`) and `test_check.py`.
2. Builds the `no_std` core for `aarch64-unknown-none-softfloat`.
3. Builds the host compositor twice, clean and with `--features drop-damage`, plus the libwayland test client `client/tirol-wl-test.c`.
4. Builds the guest harness `guest/` twice, clean and with `drop-damage`.
5. `check.py` runs the host compositor on a Unix socket and connects the real libwayland client. It then asks for a readback and compares the frame pixel for pixel with an expected frame computed independently in Python from `vectors/scene.json`. With `--qemu` it also boots each guest build, waits for `X01 GUEST DONE` on serial, checks the F03 thread ledger line, and takes QMP `screendump` of the display: once with `ramfb`, once with `virtio-gpu-device` on virtio-mmio (no ramfb). The two verdicts below are then applied again to each pair, and every guest case must also print `TIROL THREADS F03 end ProcessExit spawned 2 ... client_exit Some(0) ... released 2 held 0` with at least 4 switches.

Cases and verdict:

| case | build | must |
|---|---|---|
| `clean` | default | readback equals expected, 2 windows mapped, no errors or `T0 UNSUPPORTED` in the logs |
| `negative-drop-damage` | `drop-damage` (ignores `wl_surface.damage_buffer`) | readback fails, with the difference exactly the stale rectangle `104,88 120x80`, and the frame equals the stale model |
| `guest-clean` | guest, default | ramfb screendump equals expected; same log rules |
| `guest-negative-drop-damage` | guest, `drop-damage` | screendump fails on exactly `104,88 120x80`, and the guest log is healthy |
| `gpu-clean` | guest, default, virtio-gpu | virtio-gpu scanout screendump equals expected; same log rules |
| `gpu-negative-drop-damage` | guest, `drop-damage`, virtio-gpu | screendump fails on exactly `104,88 120x80`: the missed damage is never transferred to the host |

Committed evidence from a local debian:trixie-slim run is in `evidence/`: `results.json`, the PNGs, the logs and `environment.txt`.

Proposed CI row (the coordinator adds it):

```
{ name: "X01 desktop/compositor QEMU", run: "desktop/compositor/check.sh --qemu", apt: "libwayland-dev wayland-protocols pkg-config" }
```

## Design

- `src/region.rs`: rectangles and disjoint-rect regions, tested against a bitmap model.
- `src/fb.rs`: framebuffer view in the V01 layout (XRGB8888 LE, explicit stride), and premultiplied source-over blending.
- `src/scene.rs`: `Compositor` holds surfaces, views and output damage in physical pixels.
  - A commit copies only the damaged part of the client buffer into a compositor-owned texture, so a missed damage region really stays stale.
  - `render()` repaints only the accumulated damage, bottom to top.
  - A scale-1 buffer on the scale-2 output is upscaled by nearest neighbour; a scale-2 buffer maps 1:1.
  - Windows cascade at logical `(32+48n, 24+40n)`.
- `src/wire.rs`, `src/server.rs`: Wayland wire format and protocol server, transport-free. Bytes and fds go in; bytes go out. Memory comes through a `Memory` trait, so the guest can supply its own pool mapping.
- `src/host.rs`, `src/bin/host.rs` (feature `host`): a Linux adapter with Unix socket, SCM_RIGHTS, mmap and poll, through a few local `extern "C"` declarations. It takes `readback PATH` and `quit` on stdin.

- `src/script.rs`: the guest's Wayland client. It sends the same wire requests as `client/tirol-wl-test.c` over a `Conn` (a byte stream that carries pool buffers as SCM_RIGHTS carries fds), blocks on `wl_display.sync` and frame callbacks, and decodes the events. `serve()` is the compositor end of one connection; `Loopback` runs both ends in one flow for host tests.
- `guest/src/threads.rs`: kernel threads on F03's `Scheduler` (`kernel/threads`). F03 owns the thread table, run queue, ulock wait/wake, join and release ledger; this file only saves and loads x19..x30 and sp on a switch (EL1, softfloat, no timer, so threads run until they block).
- `guest/`: the bare-metal harness. It boots on A01's entry, link script and `plan()`. It places the framebuffer where V01 does (first free page, 800x600 XRGB8888, stride 3200) and puts a 16 MiB bump heap after it. The compositor renders damage-only straight into that memory. If QEMU offers a virtio-gpu on virtio-mmio, the guest uses M01's driver (`drivers/virtio-gpu`) to make that memory the backing of a 2D resource on scanout 0. After each frame it sends `TRANSFER_TO_HOST_2D` and `RESOURCE_FLUSH` for only the painted rectangles, so the host display shows exactly the tracked damage. Otherwise ramfb is pointed at the memory by fw_cfg DMA. The fw_cfg register code follows V01's `main.rs`, and V01's pure helpers (`find_file`, `ramfb_config`) are used as a library.

The library is `no_std` + `alloc` and has no dependencies. Smithay and wlroots were not used. The Tirol guest presents a Darwin/XNU ABI with no Linux epoll, memfd, DRM or udev, and both of those stacks assume them. A small core that can be dropped into the guest was the shorter path, and it avoids importing external source before A11 review.

Globals: `wl_compositor` v4, `wl_shm` v1 (argb8888, xrgb8888), `wl_output` v3 (scale 2), `xdg_wm_base` v1.

Supported requests:
- `wl_surface`: attach, damage, damage_buffer, frame, commit, set_buffer_scale and destroy.
- `wl_compositor.create_region` and `wl_region`.
- `wl_shm_pool`: create_buffer, resize and destroy.
- `xdg_surface`: get_toplevel and ack_configure.
- `xdg_toplevel`: set_title, set_app_id and set_parent(null).

Accepted as inert hints: `wl_surface.set_opaque_region` and `set_input_region` (the CPU path does not skip occluded pixels yet), `set_buffer_transform(normal)`, `xdg_surface.set_window_geometry` (no decorations), and `xdg_toplevel.set_min_size` and `set_max_size` (no interactive resize).

Buffers are released right after commit, because the pixels have been copied.

Anything else traps with `T0 UNSUPPORTED <iface>.<request>` in the log and a `wl_display` implementation error. That covers:
- `xdg_wm_base.create_positioner` and `xdg_surface.get_popup`;
- `xdg_toplevel` show_window_menu, move, resize, (un)set_maximized, (un)set_fullscreen and set_minimized, and set_parent with a non-null parent;
- `wl_surface.attach` with a nonzero offset and `set_buffer_transform` other than normal.

Subsurfaces, seats and input are not advertised.

## Stubs

- **V01 (kernel/bootscreen, merged)**: used. The guest harness scans out to its ramfb layout, and `guest-clean` proves the frame on the display.
- **F03 (kernel/threads, accepted)**: used. The guest runs the client and the compositor as two threads on F03's scheduler, joined by a socket pair; each side blocks in F03's ulock wait until the other writes or hangs up. The compositor joins the client, and the boot context checks F03's release ledger (both stacks released, none held). Still not a separate process or a real libwayland client: the guest has no EL0 processes, Unix sockets or libc yet (kernel/bsd), and no timer preemption in this harness.
- **M01 (drivers/virtio-gpu, merged)**: used. The virtio-gpu scanout uses 2D over virtio-mmio only. `gpu-clean` is the ticket's positive gate: the window appears on the virtio-gpu display, and the host readback matches. The guest does not use virtio-pci, Venus or blob scanout yet.
- No MMU or caches in the guest harness yet. With caches on, the framebuffer needs cleaning to the point of coherency before scanout (see V01's notes).

## Provenance

See `PROVENANCE.json`. The code is original, written from the public Wayland wire format and the interface facts in `wayland.xml` and `xdg-shell.xml` (MIT). No compositor code was copied. The test client links the system libwayland-client. The xdg-shell glue is generated by wayland-scanner at build time and never committed.
