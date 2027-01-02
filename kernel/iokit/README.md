# tirol-iokit (K07)

A minimal IOKit for Tirol: an IORegistry holding Tirol's own device tree, service matching,
registry property reads and one user client, served over the real IOKit MIG interface
(subsystem 2800, `host_get_io_main` 205). No Apple kexts. `no_std`, `forbid(unsafe_code)`,
no allocation; depends only on F05 (`runtime/mig`).

```
IOService root
└── tirol-virt        IOPlatformExpertDevice  model (OSData "Tirol1,1\0"),
    │                                         IOPlatformSerialNumber (OSString), IOPlatformUUID
    ├── display0      TirolDisplay   user client type 0: selector 0 = get_mode
    ├── keyboard0     TirolHIDKeyboard
    ├── gpu0          TirolGPU       no user client
    └── audio0        TirolAudioDevice no user client
```

```sh
kernel/iokit/check.sh          # fmt, clippy -D warnings, 12 host tests, 9 mutants, aarch64 build
kernel/iokit/check.sh --qemu   # + boots qemu/ and compares the EL0 transcript
```

## Tests

- Positive (host and QEMU): the probe walk `IOServiceGetMatchingServices(IOServiceMatching
  ("IOPlatformExpertDevice"))` → one entry; class, name, entry id; `model` read as OSData,
  `IOPlatformSerialNumber` and `IOPlatformUUID` as OSString via `get_property_bin_buf`
  (the `IORegistryEntryCreateCFProperty` route) — with zero `T0 UNSUPPORTED` lines.
- Negative: `IOConnectCallMethod` selector 7 on the display client returns
  `kIOReturnUnsupported` (0xe00002c7) and logs `T0 UNSUPPORTED 1 iokit_method_7`; opening
  gpu0 logs `iokit_open_gpu0`; a too-small receive buffer gives `MACH_RCV_TOO_LARGE` and the
  reply's rights are destroyed; after `IOServiceClose`, calls give `kIOReturnNotOpen`.
- Host tests also cover refusals (foreign task port, main-port routines on entries, other
  planes, recursive lookups, OOL), send errors, name generations and table exhaustion, and a
  totality fuzz over malformed messages.
- `mutants.py` plants 9 bugs (unsupported selector succeeds, not logged, matching ignores
  class, property types swapped, privilege and open checks dropped, stale names); each fails
  a test.
- `qemu/` (debug, QEMU virt, TCG; boot adapted from K02/B06) runs the probe from EL0: the
  task issues real `host_self_trap`, `mach_msg_trap` (SEND|RCV on its reply port) and
  `mach_port_deallocate` traps; teardown returns every frame, table and IOKit name. The
  transcript must equal `qemu/expect/pass.txt`; the same run must fail against a copy missing
  the `T0 UNSUPPORTED 1 iokit_method_7` line.

## Stubs

- Message routing: F04 (`kernel/mach`) has no kobject dispatch and a 332-byte send limit, so
  the QEMU harness routes `mach_msg` to IOKit names (`Server::is_ours`) straight to
  `Server::handle` and copies the reply out. IOKit names live in the server's own table, not
  in the task's IPC space.
- The EL0 task does the traps, but the request bytes are written by the harness (stand-in for
  IOKitLib's MIG stubs); no Mac-built binary runs yet.
- The display mode is static (1024×768, stride 4096, `XR24`); no framebuffer is touched.
- No OOL data in or out, no async methods, no notifications, one plane (`IOService`),
  no `kIORegistryIterateRecursively`, no properties on open, no property writes.

Every refusal returns `kIOReturnUnsupported` (or `MIG_BAD_ID` for unknown host routines) and
logs `T0 UNSUPPORTED <launch> <what>`: `iokit_<routine id>`, `host_<id>`, `iokit_method_<n>`,
`iokit_open_<node>`, `iokit_open_type_<n>`, `iokit_open_props`, `iokit_method_ool`,
`iokit_ool`, `iokit_plane`, `iokit_recursive`, `iokit_prop_keys`, `iokit_uc_registry`,
`iokit_match_key`, `iokit_match_nested`, `iokit_match_property`, `iokit_match_too_many`,
`iokit_oss_float`, `iokit_oss_indexed`, `iokit_oss_ref`, `iokit_oss_set`, `iokit_no_reply`.

## Unknowns

- Wire layouts follow MIG rules applied to `device.defs` (xnu-12377.121.6, hashes in
  `PROVENANCE.json`), not bytes captured from a Mac. `probe/k07probe.c` is the Mac-side probe
  (public IOKit API); it has not been built or run (no Mac in this worker), so the "Mac-built
  probe" half of the positive gate is open.
- Whether real IOKitLib sends `get_property_bin_buf` with an empty plane and 4096-byte
  buffer for `IORegistryEntryCreateCFProperty` on this release is unverified.
