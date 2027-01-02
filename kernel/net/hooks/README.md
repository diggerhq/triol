# K06-2 TCP faults

Run `kernel/net/hooks/check.sh` from the repository root. It stages #380
(e50de82e) with this checkout's K06, F10 and VFS in a temporary directory.
It checks the release library with nm, runs host delivery tests, compares
the original and hooked lossy_stream against the recorded totals, and
requires an ignored-drop mutation to fail the delivery assertion.

For #380, re-pin prepare.sh to a commit containing these files, then run
`git apply --directory=kernel/net-tcp kernel/net/hooks/link.patch` from
the root. The patch targets the sole injection site in tests/link.rs after
both flushes and before the peer reads. It keeps the original RNG, payloads,
deadlines and assertions. No change to K06-1-1's hub copy or protocol
registration is needed for its existing dispatch tests.

Include tcp.rs beside the test's crate-root hub module. Under cfg(test)
it extends Hub with inject_tcp and swap_tcp. Call inject_tcp once per
destination batch. Return Pass, Drop or Delay for each TCP frame. Append
the returned delayed frames to queues[dst] when the simulated clock reaches
the desired tick. swap_tcp exchanges the leading pair only if both are TCP
and its closure returns true. Only use with K06-1's trusted Ethernet II
frames (unfragmented IPv4, no IP options). Classification skips other
traffic and does not validate packet lengths or checksums for the stack.

Original Apache-2.0 code. The adapter patch uses Tirol's K06-1 link test
and its vector.json at the pinned revision. No third-party sources.
