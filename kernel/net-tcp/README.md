# K06-1 · TCP over virtio-net

Claimed on worker/K06-1. K06 at 97755465928cea07d8d71155c8bbcfe1655182d3
has no en0 protocol hook. Reproduce from the repository root with
`git show 9775546592:kernel/net/src/stack.rs | sed -n '932,950p'`.
This crate supplies its own socket trait pending K06 integration.

## Reproduce

Run `kernel/net-tcp/check.sh` from the repo root with Rust 1.90.0, rustfmt,
aarch64-unknown-none-softfloat, Python 3 and qemu-system-aarch64 with
virt-8.2 and slirp. Preparation uses the local Git object for K06 (fetches
the exact SHA if absent), extracts kernel/net under ignored build/ and
links its expected dependency paths to this checkout's F10 and F01.
Cargo runs offline. The only test traffic is on the in-memory hub and
from the guest to slirp's 10.0.2.2 loopback alias. The host binds two
ephemeral IPv4 loopback ports and listens on just one.

For the interface reproducer alone, from this directory run
`./prepare.sh && RUST_MIN_STACK=8388608 cargo test --locked --offline --release --test link pinned_k06_gap -- --exact`.
The assertion records the unsupported return from a real K06 Net::connect
on an allowed nonlocal IPv4 stream. The test needs updating when the
coordinator adopts a new pin with the hook.

## Adapter

Create one Tcp per resolved tuple with the F10 policy, peer MAC and
fresh initial sequence number. Call listen for a preselected peer or
connect for active open. Drive input with demultiplexed frames and call
flush after each operation and on timer ticks, even when idle. Both
take monotonic milliseconds. A successful write queues bytes. Retry
EAGAIN after polling, including close while data remains unacknowledged.
After close, keep polling through TIME_WAIT. Ret::Signal is the request
to the signal layer. See guest.rs for a complete active open.

This first slice uses a single outstanding segment, a 4096-byte receive
queue and cumulative ACKs. It drops gaps and overlaps for retransmission.
IPv4 only, fixed IP header, no fragments, SACK, scaling, urgent data,
listener backlog, general congestion controller or production ISN source.
It is intended for the isolated segment. It does not establish full RFC
compliance or EL0 BSD integration. The guest ends at TIME_WAIT after
sending the final ACK. Host tests exercise expiry and restart.

## Origin

Original Rust, Python, shell and vectors for this ticket under the repository
Apache-2.0 license. Protocol references are RFC 9293, RFC 6298 and RFC 826.
The EL1 fixture adapts the repository's pinned K06 QEMU startup, clock,
PL011 and MMIO patterns and uses its linker script. Tests import its hub
unchanged. No third-party implementation or SDK imported.
