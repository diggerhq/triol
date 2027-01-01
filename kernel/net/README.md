# kernel/net — K06: BSD sockets, PF_ROUTE and guest-local DNS

`tirol-net` is the BSD socket layer a Darwin process sees, over F10's virtio-net
driver (`drivers/network`) and F01's VFS (`kernel/vfs`). `no_std`, no `unsafe`, no
external crates.

| Module | What |
|---|---|
| `abi` | Darwin numbers: syscalls, errno, `AF_*`/`SOCK_*`/`SO_*`/`MSG_*`, record lengths, cmsg helpers |
| `addr` | `sockaddr_in`/`in6`/`un` parsing and writing (`sa_len` first, Darwin style) |
| `stack` | Sockets: Unix stream/dgram with `SCM_RIGHTS`, TCP over loopback (v4/v6) and registered en0 (v4), UDP (loopback and en0 via F10) |
| `route` | `lo0`/`en0`, `PF_ROUTE` `RTM_GET`, `sysctl` `NET_RT_IFLIST`/`NET_RT_DUMP` (the data `getifaddrs` reads) |
| `fdt` | Per-process descriptor table: sockets and F01 file handles, shared open-file references for passing |
| `sys` | The Darwin entry points (`socket`… `recvmsg`, `socketpair`, `ioctl FIONREAD/FIONBIO`, `fcntl`, `sysctl`); `Ret::Unsupported` for the rest |
| `dns` | `/etc/hosts` and `/etc/resolv.conf` in F01; one-query UDP resolver to the segment's nameserver |

Semantics covered: `SO_NOSIGPIPE` and `MSG_NOSIGNAL` (EPIPE instead of SIGPIPE),
`SO_NREAD` (first datagram for UDP, queued bytes for streams), `FIONREAD`, non-blocking and
blocking calls (`Ret::Block` with a timeout; the caller re-issues), descriptors passed
over Unix sockets (files keep their shared offset), `MSG_CTRUNC` with the unreceived
rights closed, last-close semantics, ephemeral ports from 49152.

## Checks

```sh
kernel/net/check.sh          # stage F10 and K06-1, lint, host tests, guest builds, mutants
kernel/net/check.sh --qemu   # + isolated K06 regressions and local SLIRP TCP guest
```

Needs rustup 1.90.0 with `aarch64-unknown-none-softfloat`, git, python3 and, for
`--qemu`, `qemu-system-aarch64` 10+ listing `virt-8.2`.

The guest harness (`qemu/`) boots a minimal EL1 kernel that runs EL0 programs
(`svc #0x80`, Darwin numbers in x16) against this layer, with two virtio-net devices on an
isolated `-netdev hubport` (no host backend; `run.py` refuses any). The second NIC is
F10's fixture host (ARP, ICMP, DNS on 10.0.88.1). Records: `K06Q CASE <name> PASS|FAIL`,
`K06Q PASS|FAIL`, `T0 UNSUPPORTED <pid> <what>` (grammar-checked against `qa/runner/t0.py`).
The `neg-swap-sigpipe` build swaps SIGPIPE and EPIPE and must fail exactly `sigpipe` and
`nosigpipe`. Logs and ELF hashes: `evidence/`.

## Limits

- No Mac reference capture: layouts and behaviour are from public documentation, not
  graded against a Mac profile. The guest programs are Rust EL0 code, not Mac-built Mach-O.
- Without registration, TCP on en0 returns `Unsupported("tcp_segment")`.
- Unix socket names live in the layer, not as F01 nodes; no `unlink` of them.
- SIGPIPE is returned as `Ret::Signal`; delivering it is the signal layer's (F03/K03).
- Harness processes share one address space (MMU off); descriptor tables are separate.
- No garbage collection of in-flight descriptor cycles.

## Stubs

- F10 is fetched at a pinned commit of `worker/F10` (`tools/fetch-f10.sh`) until it merges.
- `tests/common/hub.rs`: in-memory hubport (F10's is `cfg(test)`).
- `qemu/stubs/vectors.S`: F03's exception entry, copied until F03 merges.
- Harness `open(2)` (nr 5) is glue calling F01 directly; Darwin `open` belongs to kernel/bsd.

## K06-1-1 en0 streams

Run `tools/fetch-tcp.sh` here before standalone Cargo commands. K06-1
already imports K06's ABI and Ret, so the adapter crate depends on both
and the guest selects it with feature `tcp`. Only the staged manifest paths
change. The upstream source and link tests run unchanged. The original
gap test is the no-hook control. `adapter/tests/dispatch.rs` repeats it
with registration, covers timer-driven recovery, passive open, close,
shared UDP and concurrent streams. Ignoring the destination port selects
the wrong control block in `same_ips_different_ports`. K06-1 then rejects
the misdirected SYN-ACK during its independent tuple check.

Register one static `Adapter<N>` with a resolved neighbor, MAC and initial
sequence seed. Call `Net::tick` on scheduler ticks even after last close
for retransmits, deferred FIN and TIME_WAIT. Socket calls and
`poll_stream` also drive progress using Env milliseconds. The NIC wrapper
holds eight TCP frames across F10 polls. Overflow relies on retransmission.
F10 handles ARP and UDP as before. `segment().nic().inner` exposes the
underlying device. Unregister requires an idle transport.

The separate `qemu/tcp.py` run uses the existing EL0 SVC path. Only
10.0.2.2 (SLIRP host alias) is allowed by the guest segment policy.
Three loopback ports are held for echo, refusal and abortive close.
The unused fixture NIC stays isolated. The host verifies the byte pattern
and EOF. See `evidence/K06-1-1.txt` for results and SHA-256 values.
The guest uses eight control blocks, a fixed seed and the known SLIRP MAC.
This is a test configuration for one neighbor. No production neighbor
discovery, OS-wide scheduler wiring or poll(2) syscall is claimed.

### Additional stub

`tools/fetch-tcp.sh` stages K06-1 #380 at
`e50de82e9cf6686f50fc51f43e26e6e0ca2ae394` as a Cargo path dependency
until integration. F10 remains pinned separately.
