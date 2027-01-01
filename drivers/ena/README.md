# tirol-ena (EC03)

Elastic Network Adapter driver for EC2 Graviton: device reset, admin queue (AQ/ACQ), async
event queue (AENQ), one TX and one RX queue pair in host-memory placement, MSI-X (vector 0
admin/AENQ, vector 1 I/O), and a minimal IPv4 client that takes a DHCP lease from the VPC
and completes one outbound TCP handshake.

QEMU cannot emulate ENA, so the driver is tested against a host-side model of the ENA
admin and queue protocol plus a fake VPC (`tests/model`). The one real-instance run comes
later under the coordinator's AWS spend rules.

```
src/platform.rs   stub of the EC01 PCIe function API: ids, enable, MSI-X, BAR0 MMIO, DMA, delay, serial log
src/regs.rs       register map, opcodes, feature ids, descriptor layouts (from public docs; see PROVENANCE.json)
src/dev.rs        Ena<P: Platform>: probe/reset, admin, AENQ, TX/RX rings, handle_irq
src/net.rs        Nic trait + ARP, IPv4, UDP, DHCP client, one TCP handshake (not ENA-specific)
tests/model/      ENA device model + VPC (DHCP server, gateway ARP, TCP endpoint 203.0.113.10:443)
tests/host.rs     7 cases; serial transcripts land in $EC03_OUT
```

## Design

- `no_std`, no allocation, `#![forbid(unsafe_code)]`, no crates. All hardware access goes
  through `Platform`; the kernel's implementation owns the volatile accesses and barriers
  (doorbell writes ordered after descriptor writes; see `platform.rs`).
- Admin commands are polled with a 3 s timeout. A completion whose command id matches no
  outstanding command is dropped, counted (`admin_unknown`) and polling continues.
- AENQ: LINK_CHANGE tracks link state, KEEP_ALIVE is counted, FATAL/WARNING/NOTIFICATION
  are logged; an unknown group is dropped and counted (`aenq_unknown`). Serviced on `idle`
  and on MSI-X vector 0.
- RX: 64 buffers of 2048 bytes, MTU set to 1500 so frames never span descriptors. A
  completion with an out-of-range or not-posted req_id, a length outside 14..=2048, or
  without both first and last is dropped and counted (`rx_malformed`); its buffer is
  reposted when the req_id is valid, and `recv` goes on to the next completion.
- TX: request id = SQ slot; a slot is reused only after its completion; an unknown TX
  completion is counted.
- Refusals are named errors: `WrongDevice`, `NotEnoughMsix`, `ResetTimeout`, `DeviceFatal`,
  `AdminTimeout`, `AdminStatus`, `HostPlacementRefused` (device requires LLQ),
  `MtuTooSmall`, `QueueDepth`, `BadRegisterOffset`.

## Commands

```
drivers/ena/check.sh [out-dir]   # fmt, clippy (host, trust-device, aarch64), 7 host tests,
                                 # trust-device negative control, no_std aarch64 build
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, rustfmt and clippy. CI row:
`{ name: "EC03 drivers/ena", run: "drivers/ena/check.sh" }`.

## Evidence (host model, `evidence/`)

| Case | Shows |
|---|---|
| positive-dhcp-tcp | DISCOVER/OFFER/REQUEST/ACK lease 172.31.5.9/20, gateway ARP, SYN/SYN-ACK/ACK to 203.0.113.10:443 then RST; the model VPC confirms the final ACK |
| negative-malformed-rx | five malformed RX completions (req_id 999, len 4000, len 0, first-only, last-only) and one IPv4 packet with a bad header checksum are dropped and counted; DHCP and TCP still complete |
| negative-unknown-admin | an admin completion with an unknown command id during probe and an AENQ event of group 42 are dropped and counted; probe and DHCP still complete |
| wrap | 259 frames received in order and 259 sent: both rings wrap four times (phase flips) |
| irq | MSI-X vectors 0 and 1 are raised, handled and re-armed |
| refusals | wrong device id, LLQ-only device, stalled admin queue, one MSI-X vector, MTU 576, TCP RST: each a named error, no hang |
| neg-trust-device | with `--features trust-device` (no completion checks) exactly the two malformed-input tests fail |

## Stubs and limits

- **EC01 (kernel/pci) is stubbed** by `Platform`. Nothing here has run in a guest yet.
- The model and the driver share one reading of the ENA layouts (`regs.rs`). The model
  checks the driver's behaviour, but it cannot catch a field both read the same wrong way.
  That check is the EC2 run, which has not happened.
- Known gaps a real instance may expose: LLQ (device-memory placement) is not implemented;
  if the instance type requires it, probe fails with `HostPlacementRefused`. The readless
  MMIO read mechanism and TX meta descriptors are not used. No host-info feature is set.
- Not a TCP stack: one handshake, then RST. No IP fragments, no retransmit beyond the
  handshake/DHCP retries.
