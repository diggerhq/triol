# tirol-network (F10)

Isolated networking for Tirol, **off by default**. Loopback stream sockets, one isolated
Ethernet segment carrying UDP to allow-listed fixture hosts, a DNS resolver that only asks
fixture servers, and a bounded virtio-net driver. Nothing here can reach the host or the
internet: QEMU gets two NICs on an internal hub and no host backend at all.

```
guest (QEMU virt, aarch64, TCG, MMU off)
 client stack  -- virtio-net 52:54:00:88:00:02 --+
  10.0.88.2                                       |  -netdev hubport,hubid=0   (no user/tap/socket:
 fixture host  -- virtio-net 52:54:00:88:00:01 --+   "hub 0 is not connected to host network")
  10.0.88.1  DNS :53, request service :80       filter-dump -> client.pcap (read by check.py)
  10.0.88.9  allowed but absent (timeouts)
```

## Design

- `src/policy.rs`: `Policy::default()` is disabled; every socket call returns `NetDown`
  and nothing is built or sent. `Policy::loopback()` enables 127/8 only;
  `with_segment()` adds one segment (prefix /8../30) and up to 8 allowed hosts. `route()`:
  127/8 is loopback, an allowed host is the segment, everything else is `Denied`
  (`ENETUNREACH` 51: nothing off the fixture segment is routable).
- `src/loopback.rs`: 16 stream sockets on 127/8, 2048-byte buffers, backlog ≤ 4, ephemeral
  ports from 49152. Calls never block: they take `Wait { start, now }` and return
  `WouldBlock` until `SO_RCVTIMEO`/`SO_SNDTIMEO` has passed, then `TimedOut`. Refused
  without a listener; half-close (`shutdown(Write)` gives the peer EOF after buffered
  bytes, the reverse direction keeps working); close with unread data resets the peer;
  writing after the peer's clean close is `Pipe`; closing a listener resets its pending
  connections. Sockets are `(index, generation)` handles, so a stale handle is `BadSocket`.
  Blocking uses F03's ulock: on `WouldBlock` the thread calls
  `ulock_wait(wait_key(s), wait_seq(s) == before)`, and after each operation the caller
  passes every `take_wake()` key to `ulock_wake`. `src/f03.rs` runs recv, send, accept,
  connect, half-close, reset and close sleepers on F03's `Scheduler`, a change that lands
  before the sleep (`Again`, no lost wake-up) and, as the negative control, a sleeper
  without the compare or without the wake that never runs again.
- `src/wire.rs`: Ethernet II, ARP (RFC 826), IPv4 (RFC 791, header checksum RFC 1071, DF,
  fragments refused) and UDP (RFC 768, checksum required on receive).
- `src/seg.rs`: the segment endpoint. The policy is checked before any frame is built;
  ARP is answered and learned only for allowed hosts; inbound UDP is accepted only from an
  allowed source, to our address and MAC, on a bound port; everything else is dropped and
  counted. ARP resolution sends 3 requests spread over the timeout, then `TimedOut`.
- `src/dns.rs`: RFC 1035 queries and answers, names validated (LDH, ≤ 63/253 bytes),
  compression pointers only backwards and bounded. The resolver ignores answers from the
  wrong address or with the wrong id; NXDOMAIN and NODATA are `NameNotFound`, other rcodes
  `ServerFailure`, a wrong question echo `BadResponse`. `localhost` is answered locally
  (RFC 6761). There is no forwarding and no public server.
- `src/virtio_net.rs`: virtio-mmio v2, modern devices only. Negotiates VERSION_1 and MAC
  and nothing else (no offloads, no merged buffers, no control queue). 8 receive buffers
  of 1536 bytes, one transmit in flight polled with a bound. Every used entry is checked
  (id, length between header+14 and the buffer, `num_buffers ≤ 1`); a bad entry, a timeout
  or DEVICE_NEEDS_RESET marks the driver broken until `recover()`. QEMU leaves
  `num_buffers` 0 for frames from a peer without a vnet header, so 0 is read as one buffer.
- `src/fixture.rs` (feature `fixtures`): the fixture host. Zone: `fixture.tirol.test` →
  10.0.88.1, `absent.tirol.test` → 10.0.88.9, `broken` → SERVFAIL, `slow` → no answer,
  `garbled` → answers another name, anything else NXDOMAIN. `GET /hello HTTP/1.0` → 200.
  It counts every frame addressed off the fixture set as a leak. Host tests wire it to an
  in-memory hub.
- `src/guest.rs`, `src/entry.S`, `link.ld`: bare-metal harness (copied from F09's) that
  runs the cases below and powers off with PSCI.

## Evidence (`check.sh --qemu`)

| Case | Shows |
|---|---|
| default-off | default policy: no loopback socket, no endpoint, 0 frames on the wire |
| loopback-request | GET on 127.0.0.1:8080 → 200, clean close, no sockets left |
| loopback-errors | refused, address in use, a real 50 ms receive timeout, half-close, reset, pipe, denied |
| segment-request | `fixture.tirol.test` resolved by the fixture DNS, then GET → 200 |
| dns-failures | NXDOMAIN, no forwarding (`example.com`), SERVFAIL, garbled answer, 200 ms timeout |
| segment-timeout | allowed but absent host: 3 ARPs, then `TimedOut` |
| denied | 93.184.216.34, 10.0.88.99, 10.0.88.255 and DNS via 8.8.8.8: `Denied`, no frames, no leak |
| argv-isolated, argv-guard | only `hubport` netdevs; user/tap/socket/stream/hostfwd/`-nic` refused |
| no-host-sockets | QEMU's fds sampled every 20 ms while it runs: no TCP/UDP/raw socket |
| capture-no-leak | the host parses QEMU's own capture: every client frame is ARP/UDP to a fixture address |
| capture-request | the capture holds the DNS answer and the 200 response |
| capture-matches-guest | frames in the capture = frames the guest driver sent |

**Negative control:** the `leak-policy` build skips the policy check. The guest's
`denied` case fails and the host capture check flags the ARPs for 93.184.216.34;
`check.sh` requires both. `check.py --self-test` shows the socket scan catches a process
holding a UDP socket and the capture check flags frames to public addresses.

## Commands

```
drivers/network/check.sh            # fmt, clippy (host and guest), 54 host tests,
                                    # checker self-test, guest builds, W+X check
drivers/network/check.sh --qemu     # plus the QEMU run and the leak-policy negative control
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, rustfmt, clippy, binutils
`readelf`, python3 and `qemu-system-aarch64` ≥ 8.2 (hubport and filter-dump). Evidence in
`evidence/` was produced with the versions in `evidence/versions.txt`.

## Boundary with K06

F10 stops at loopback, the segment endpoint, the NIC driver and fixtures. K06 owns: BSD
socket calls and Darwin options, the final errno mapping (`NetError::darwin_errno` is a
proposal), TCP and ICMP on the NIC (a stream connect to a segment host returns
`Unsupported`), Unix sockets, PF_ROUTE, and the guest DNS path (`resolv.conf`/mDNSResponder
emulation on top of `dns::resolve`).

## Stubs

- **Timed sleeps:** F03's ulock wait has no timeout, so a sleeper with
  `SO_RCVTIMEO`/`SO_SNDTIMEO` must also be woken by the kernel timer to see `TimedOut`.
  That glue belongs to the socket layer (K06); F10's calls already return `TimedOut` on
  retry once the deadline has passed. The single-threaded QEMU harness retries on the timer.
- **No interrupts:** the NIC is polled, and segment calls wait through `Env::idle`;
  interrupt-driven receive (and sleeping there) waits for the kernel's IRQ plumbing.
- **Single segment, IPv4 only:** no IPv6, no routing, no DHCP; addresses come from the
  policy.
