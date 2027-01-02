# drivers/netvsc (AZ07)

Hyper-V network VSC: NetVSP over VMBus with RNDIS framing, exposed as a `Link` (send and
receive whole Ethernet frames), plus the smallest IPv4 client that proves the link on serial:
a DHCP lease from the Azure fabric, ARP for the router, one outbound TCP handshake. Written from
public Hyper-V, MS-RNDIS and IETF documents; see `PROVENANCE.json`.

## Layout

- `src/netvsc.rs` — NetVSP init with version fallback (6.1 → 6.0 → 5 → 4 → 3.2 → 1), NDIS
  config and version, receive buffer (id `0xcafe`) and send buffer over GPADLs, RNDIS
  INITIALIZE, permanent MAC query, packet filter; the data path (send through send-buffer
  sections, receive from transfer-page packets, every one completed).
- `src/nvsp.rs`, `src/rndis.rs` — message layouts; bounded parsers for host input.
- `src/wire.rs`, `src/stack.rs` — Ethernet, ARP, IPv4, UDP, TCP, DHCP; `stack::probe` prints
  the serial evidence lines.
- `src/vmbus.rs` — `Transport` over AZ05's `tirol-vmbus` channel (see Stubs).
- `src/guest.rs` — bare-metal aarch64 harness for QEMU `virt`.
- `tests/model/` — independent netvsp host model and fabric (DHCP server, gateway, TCP
  endpoint) with fault injection; `tests/host.rs` — 34 tests.
- `vectors/` — expected transcripts and `az07.json` (machine-readable test vector).

## Error model

Host input is untrusted. A transfer-page packet is checked for page set, range count and its
NetVSP message; each range must lie inside the receive section; each RNDIS message is checked
for type, length, data bounds, frame length and OOB/per-packet-info bounds. Anything that
fails is dropped and counted (`Stats::rndis_dropped`, `last_drop`, `xfer_dropped`) and the
packet is still completed, so the host gets its buffer back and receiving continues. Send
completions must name a busy section (strays are counted, never trusted). The stack matches
DHCP replies by transaction id and client MAC, drops IPv4/UDP/TCP with bad checksums, and
takes a SYN-ACK only if it acknowledges our SYN. Unimplemented entry points
(`open_subchannels`, `set_offloads`, `set_mtu`, `close`) return `Unsupported`, printed as
`T0 UNSUPPORTED netvsc <code>`.

## Commands

```
drivers/netvsc/check.sh [--qemu] [out-dir]   # from anywhere; exits non-zero on failure
```

Runs fmt, clippy (host and guest), 34 host tests, three negative-control builds that must fail
exactly their tests (`no-rndis-check`: 5 malformed-RNDIS tests; `no-xid-check`: foreign DHCP
offer; `no-ack-check`: 2 wrong-ack SYN-ACK tests), the guest build with a W+X check, and with
`--qemu` the harness transcript vs `vectors/qemu-probe.expected`. Needs rustup 1.90.0
(aarch64-unknown-none-softfloat, clippy, rustfmt), readelf, qemu-system-aarch64 ≥ 8.2.

## Stubs

- **AZ05 (PR #89, not on main).** Path dependency on `../vmbus`; builds only on worker/AZ05.
- **AZ05 interface gaps, worked around in `src/vmbus.rs`.** `Vmbus::recv` drops the
  transfer-page header (page set and ranges), and there is no call to send a completion
  packet. The adapter peeks the header from the inbound `Ring` and sends completions with
  `Ring::send`. Proposed follow-up for AZ05: expose the header in `recv` and add
  `send_completion`. Minimal failing example: `peek_head_reads_xfer_header_that_ring_recv_drops`.
- **Channel open and memory (AZ02/AZ03).** Opening the network offer and allocating
  2 MiB + 1 MiB of host-visible pages needs a booted Azure kernel with a page allocator;
  the harness stops at `T0 UNSUPPORTED netvsc connect_needs_az02` on Hyper-V.
- **QEMU has no VMBus.** On QEMU the harness proves only the probe and the RNDIS
  drop-then-receive control on target; the driver itself runs against the host model.
- **Protocol facts to CONFIRM on Azure:** version list, section sizes, NDIS 6.30 choice,
  wire server address in DHCP, RNDIS status codes.
- **Azure VM run.** The positive case (DHCP lease and one TCP handshake on serial) is not run;
  it waits for the coordinator's spend rules.

## Status

Host model and QEMU checks pass. Not yet run on Hyper-V or Azure.
