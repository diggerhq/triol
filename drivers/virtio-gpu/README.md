# tirol-virtio-gpu (M01)

Kernel virtio-gpu driver for QEMU's virtio-gpu: 2D scanout, resources, Venus (Vulkan) and
cross-domain context creation, and blob resources mapped into guest tasks. X01 (compositor)
is the consumer. It reuses F09's virtio-mmio register access (`tirol_virtio::mmio`) and adds
a modern virtio-pci transport, because QEMU offers Venus only on `virtio-gpu-gl-pci`.

```
guest (QEMU virt-8.2, aarch64, TCG)                          host (QEMU)
Gpu<MmioTransport>  virtio-mmio v2  ---> virtio-gpu-device        2D, readback via screendump
Gpu<PciTransport>   virtio-pci 1.x  ---> virtio-gpu-pci           2D, readback via screendump
Gpu<PciTransport>   virtio-pci 1.x  ---> virtio-gpu-gl-pci        venus=on blob=on hostmem=64M
                                          (virglrenderer + Mesa lavapipe, SDL GL under Xvfb)
```

## Design

- `src/proto.rs`: the virtio-gpu wire format (virtio 1.2 §5.7), encoded field by field in
  little-endian, no `repr(C)` casts. Encoders refuse short buffers; parsers refuse short
  responses.
- `src/transport.rs`: the `Transport` trait, `MmioTransport` over F09's `Regs` (requires
  magic and version 2, modern only) and `PciTransport` over the common, notify and device
  config capabilities.
- `src/pci.rs`: ECAM enumeration on bus 0, BAR sizing and assignment from the board's PCI
  window, vendor capability walk including shared memory region 1 (hostmem).
- `src/gpu.rs`: `Gpu<T>`. Negotiates VERSION_1 plus VIRGL, EDID, RESOURCE_UUID,
  RESOURCE_BLOB and CONTEXT_INIT where offered; refuses legacy devices and checks
  FEATURES_OK. One control queue of 8 descriptors, one command in flight (request,
  response), polled with a bound. The response buffer is poisoned before each command.
  - Device errors (`RESP_ERR_*`) leave the driver usable.
  - A timeout, a foreign descriptor id or a used length outside the header and buffer size
    mark it broken: every later call returns `Broken`.
  - Range checks (stride, backing size, scanout index, context id) run before anything is
    posted.
  - `Surface::new` accepts only packed B8G8R8X8 (stride = width × 4). Any other stride
    would shear the image on the host.
  - `ctx_create` sends CTX_CREATE with `context_init` = capset id only when the device
    offers CONTEXT_INIT and advertises that capset. QEMU 10/11 acknowledge a context for an
    unknown capset, so the driver cannot rely on the host to refuse it.
- `src/vm.rs`: `MachVm`, the slice of K02 used to map guest blobs into tasks
  (`mach_make_memory_entry_64`, `mach_vm_map`), and `StubVm` (see Stubs).
- Unimplemented entry points return `Error::Unsupported(name)`. The harness prints them as
  `T0 UNSUPPORTED virtio-gpu.<name>`: `venus`, `cross-domain`, `resource-blob`, `hostmem`
  and `venus-reply`.
- `src/guest.rs`, `src/entry.S`, `link.ld`: bare-metal harness at 0x40200000 with the MMU
  off (from F09). It finds the GPU on virtio-mmio or PCI and then runs these steps:
  1. features and capsets;
  2. Venus capset data and context 1;
  3. a context for capset 0x7f, refused locally (the host's answer is recorded);
  4. cross-domain;
  5. a 64 KiB guest blob mapped into task 1 via `MachVm` and attached to context 1;
  6. a Venus version query through SUBMIT_3D into host-visible resource 11;
  7. instance creation, first physical device, properties, a timeline signal on a logical device and teardown;
  8. a 320×240 test pattern scanned out from resource 1.
- `check.py`: boots each case, waits for `M1 READY`, takes a QMP `screendump` of the host
  framebuffer for the 2D cases and compares every pixel with the pattern it recomputes
  itself. It reads QEMU trace events (`virtio_gpu_cmd_*`) as host-side evidence for the
  Venus case and compares QMP physical memory readback with the guest version.
- `tests/host.rs`: the driver against a fake device that walks the real split ring:
  - negotiation;
  - the scanout command sequence;
  - device errors;
  - range refusals;
  - capset gating;
  - short completion, foreign descriptor and hang, which must break the driver.

## Commands

```
drivers/virtio-gpu/check.sh            # fmt, clippy, host tests, guest builds, W+X check
drivers/virtio-gpu/check.sh --qemu     # + 3 QEMU cases and the wrong-stride negative
M1_CASES=mmio-2d,pci-2d drivers/virtio-gpu/check.sh --qemu   # without Venus
```

Debian trixie packages for `--qemu`, beyond the base CI set: `qemu-system-modules-opengl
qemu-system-gui mesa-vulkan-drivers libgl1-mesa-dri virgl-server xvfb xauth`. The Venus case runs QEMU
with `-display sdl,gl=on` under `xvfb-run` when `DISPLAY` is unset. It needs no GPU:
virglrenderer renders Venus on lavapipe. `egl-headless` needs a render node, and CI has none.

## Controls

- Positive:
  - `mmio-2d` and `pci-2d`: 76800 of 76800 pixels of the host framebuffer match the pattern.
  - `venus`: the host advertises capset 4 (Venus); the guest creates context 1. QEMU's trace
    shows `ctx_create ctx 0x1, name tirol-m01-venus`, then the blob create (res 0xa, 65536
    bytes), attach and destroy. The kernel submits a 52-byte stream to context 1.
    The guest reads a 20-byte vkEnumerateInstanceVersion result from resource 11.
    QMP pmemsave checks the opcode, success, output presence and Vulkan 1.x version
    at offset zero of the PCI host memory region. With no-version-reply the same
    submission reaches QEMU but the guest must time out waiting for output.
- Negative: the `wrong-stride` build scans out with stride = width × 4 + 64. check.sh
  requires both 2D cases to fail on readback (row 0 matches; every later row is sheared).
  The stride refusal in `Surface::new` also has a host test.

## Stubs

- K02 Mach VM (`kernel/machvm`, merged in 394dd66): `src/vm.rs` `StubVm` still stands in.
  K02's `make_memory_entry` creates an entry only from a map's own anonymous or mapped range.
  It has no entry over existing physical pages (a device-pager equivalent), which a guest or
  HOST3D blob needs. Hook requested from K02: `make_memory_entry` over physical frames the
  kernel owns. Until then `StubVm` records entries and task mappings and changes no page
  tables (the harness runs with the MMU off).
- Venus wire version 1 with supports_blob_id_0 allows renderer shared memory via
  mappable HOST3D blob ID zero. This one-shot guest keeps the page mapped until reset.
  Ordinary guest backing is unsuitable for the isolated render server. Vulkan memory
  allocation, fences and a userspace driver remain open.
  SUBMIT_3D accepts up to 4064 bytes of kernel-generated words. A queue acknowledgment
  alone says nothing about renderer completion.
- Cross-domain: QEMU's virglrenderer backend does not advertise capset 5 (only rutabaga
  does), so it traps as `T0 UNSUPPORTED virtio-gpu.cross-domain` on every case.
- The version query does not draw pixels. Only the two 2D cases grade scanout.

## Physical device discovery

The standalone guest requests Vulkan 1.2 and one device. VK_INCOMPLETE is valid
when more devices are available. Each query reserves a separate range in the
same shared page. A subsequent version reply marks the end of command decoding.
The guest validates the returned handle before querying properties and the
timeline semaphore feature. The queue probe requires that feature and a graphics queue in family zero.

The checker reads all 4096 bytes with QMP, verifies the replies and markers,
and records the device name, type, API and feature in results.json. It also
requires the same capture with the physical handle erased to fail validation.

### Graphics queue signal

The guest creates a logical device with timelines enabled and retrieves
queue zero. It reads a new timeline semaphore at zero, then submits one
signal for seven with no command buffers. Up to 15 separate counter reads
can observe progress. The guest rejects any unexpected nonzero value and
times out if the counter stays zero. On success it destroys the semaphore,
device and instance.

The checker verifies queue family flags and count, handles, submit result,
counter values, markers and teardown replies in the QMP capture. The
wrong-signal build submits six and must fail on the observed six.
This tests queue synchronization only. It draws no pixels.
