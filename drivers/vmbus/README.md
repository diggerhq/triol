# tirol-vmbus (AZ05)

Hyper-V VMBus core for Arm64: hypercalls over SMCCC `hvc #0`, the SynIC message and event
pages, VMBus initiate-contact, channel offers, GPADLs, open/close and ring buffers. It is the
base for storvsc (AZ06) and netvsc (AZ07). `no_std`, no external crates.

QEMU has no Arm64 VMBus, so the protocol is tested against a host model
(`tests/model/`), and the guest run on QEMU covers what QEMU can show: hypervisor detection
on the real `hvc` path and the ring-isolation negative control on the target. The Azure
capture is still to do (see Status).

## Layout

| File | What |
|---|---|
| `src/abi.rs` | Interface facts: SMCCC ids, hypercall codes, Arm64 synthetic register names, SynIC slot layout, channel message types and offsets, ring layout, device-class GUIDs. `CONFIRM` marks values to check first on Azure. |
| `src/mem.rs` | `Region` (bounds-checked volatile window on shared memory), `Platform` trait (hvc, page allocation, relax). |
| `src/hv.rs` | Vendor-UID detection, Get/SetVpRegisters (fast), PostMessage (slow, bounded retry on INSUFFICIENT_BUFFERS), SignalEvent (fast), SynIC enable and message take/EOM. |
| `src/vmbus.rs` | `Vmbus::connect` (version negotiation 5.3 → 5.0), `request_offers`, offer table with device classes, `create_gpadl` (header + body messages), `open`, `close`, channel `send`/`recv`. |
| `src/ring.rs` | Ring producer/consumer with index and descriptor validation. |
| `src/guest.rs`, `src/entry.S`, `link.ld` | Bare-metal QEMU probe harness. |
| `tests/model/` | Host model: the hypervisor and VMBus host side, written independently of `src/` from the same public layouts. Echo service per open channel; fault hooks. |
| `tests/host.rs` | 26 tests. |
| `vectors/` | Model offer set with the expected class per GUID; expected QEMU transcript. |

## Error model

- A SynIC message of a non-VMBus type, a channel message of an unknown type, or one that is
  too short for its type is rejected with a named error (`UnknownHvMessage`,
  `UnknownChannelMessage`, `BadMessage`), counted in `stats`, and changes nothing else. The
  slot is always released (EOM when another message is pending), so a bad message cannot
  wedge the SINT.
- Ring indices are checked on every access (8-byte aligned, inside the data area), and each
  descriptor against the bytes published. On failure no index is written, the channel is
  marked broken (`ChannelBroken` from then on, both directions) and other channels are
  unaffected. A broken channel can still be closed and its GPADL torn down.
- Protocol messages this ticket does not implement return `Unsupported(what)`; the harness
  prints `T0 UNSUPPORTED vmbus <what>`. Every poll loop is bounded (`POLL_LIMIT`).
- `send_gpa_direct(ch, trans_id, byte_offset, byte_count, pfns, payload)` sends one type 9
  packet with a single GPA range (at most 32 pages) and always requests a completion. A page
  count that differs from the pages the range spans, an empty range or an offset of a page or
  more is refused with `BadArgument` before the ring is touched.

## Commands

```
drivers/vmbus/check.sh           # fmt, clippy host+guest, 26 host-model tests,
                                 # 3 negative-control builds, guest build, W+X check
drivers/vmbus/check.sh --qemu    # plus the QEMU probe graded against vectors/qemu-probe.expected
```

Negative controls: building with `no-index-check` (ring trusts the write index) must fail
exactly `negative_write_index_past_end` and `negative_write_index_unaligned`; building with
`no-type-check` (SynIC message type not checked) must fail exactly
`negative_unknown_hv_message_type`; building with `no-pfn-check` (page count trusted) must
fail exactly `negative_gpa_direct_wrong_pfn_count`. `check.sh` fails if any of these builds
passes or fails anything else.

## Guest run (QEMU)

`qemu-system-aarch64 -M virt-8.2 -cpu cortex-a72 -accel tcg -nodefaults -nic none -kernel ...`.
The probe issues the real SMCCC vendor-UID query; QEMU answers NOT_SUPPORTED, so the harness
prints `T0 UNSUPPORTED vmbus hyperv_absent` and touches no SynIC register. It then runs the
ring-isolation negative control on two rings in guest RAM and powers off with PSCI.

## Stubs

- **AZ03 (kernel/acpi, not on main):** `Discovery { vmbus_intid }` is filled by the caller.
  On Azure it comes from the VMBus ACPI device's interrupt resource.
- **AZ02 / AZ04:** no Azure boot path or SPCR console yet; the harness uses QEMU virt's PL011
  and has no page allocator, so on Hyper-V it stops after detection
  (`T0 UNSUPPORTED vmbus connect_needs_az02`).
- **F04 (kernel/mach):** not used. Offers are listed through `Vmbus::offers()`; handing
  channels to drivers as Mach ports is left to the kernel integration.
- **Interrupts:** the SINT is programmed with the discovery vector and auto-EOI, but the
  driver polls (interrupts masked). Monitor pages are allocated and passed to the host but
  not used for signalling (SignalEvent is always used).

## Status

- Host model: initiate-contact completes and the storage and network offers are listed
  (`positive_initiate_contact_and_offers`). Negative controls pass.
- QEMU guest run: probe and ring isolation pass.
- **Azure VM: pending.** Not run in this ticket (no VM started). First things to confirm
  there: the vendor UID (`HYPERV_UID`), acceptance of `TIROL_GUEST_OS_ID`, the Arm64
  register numbers, the negotiated version and `msg_conn_id`, and the real offer set.
