# Shared contracts v0

These are project choices for independent development. They are provisional until the first integration. If a measured fact conflicts, send the evidence to the coordinator. Keep a portable record at every boundary. A new version requires a migration vector and list of affected consumers.

## Common conventions

Use little-endian AArch64, a single QEMU virt TCG vCPU and a no_std ELF kernel, initially 512 MiB RAM. The target user profile is thin non-arm64e macOS arm64 Mach-O. Prefer 16 KiB pages with a capability check. Treat unsupported hardware as an explicit profile failure. A 4 KiB experiment cannot satisfy this gate. Keep offsets in bytes, addresses unsigned 64-bit, intervals half-open, lengths checked before additions and round-up, and wire fields explicit. Never cast input bytes to a host-native struct. Use fixed maximum sizes and report overflow. Version all serialized handoffs with v=0. Host tests may exchange JSON with lower-case hex strings for addresses and opaque bytes. No JSON parser is required in the kernel.

## What each boundary carries

| Producer | Consumer | v0 contract |
|---|---|---|
| A01 boot | B01 MMU, A08 runner | BootInfo with RAM ranges, DTB extent, kernel and stack spans, console MMIO and input spans, current EL, page shift and CPU features. Emit a layout manifest and reserve a non-overlapping 16 KiB input page in RAM. Host loads 16 random bytes at its start. |
| A05 image | B05 task | SegmentPlan with CPU, image kind, entry kind, pc, list of file offset, file size, VA, memory size, initial and max RWX permissions. Static profile rejects interpreter or other dependency. Loader never maps memory itself. |
| A06 memory | B01, B02, B05 | Own a new address space, map zeroed spans, copy in or out after checking permissions, protect, unmap, destroy and report live resources. No dangling pointers after unmap. Errors distinguish range, protection, out of memory and unsupported. |
| A07 trap | B02, B03 | Repr(C) 34 u64 words in this order, x0 to x30, sp_el0, elr_el1, spsr_el1. Save ESR_EL1 and FAR_EL1 as separate diagnostics. Assembly and Rust must check offsets and 16-byte stack alignment. Return Resume, Exit(status), Fault(reason), Unsupported(reason) or KernelPanic. |
| A04 fixture | B05 task | For this synthetic image only use one LC_UNIXTHREAD arm64 entry, no interpreter. Kernel owns initial SP, SPSR and zeroed unused registers. x0 points to a read-only 16-byte challenge in user memory, x1 is 16. Leave the page immediately below the single stack page unmapped. Fault probe reads SP minus two pages from its initial SP aligned to stack top. |
| A02 facts | A04, B02 | Provisional synthetic BSD call convention uses svc #0x80, x16 selector, x0 onwards arguments, x0 result, carry for positive errno on failure. v0 uses exit 1, write 4 and getpid 20. Check these facts independently. Record actual target version. Never assume this is the C ABI or a promise of raw syscall stability. |
| B02 calls | A08 runner | Treat guest stdout and stderr as arbitrary bytes. Kernel records the v0 wire protocol below on serial. A guest can only produce a data record through its descriptors. An unknown call must remain observable even if the process handles its error. |
| A03, A09 | C01, D01, gates | Manifest contains provenance, SHA-256, environment, installed runtime version, argv, stdin, cwd, fixture files, expected stdout, stderr, exit or signal, file effects, normalization rules, capture OS, arch and tool versions. Use encoded bytes for non-text. Never compare a rebuilt substitute. |
| A12, C03 | C05 startup | LinkPlan with main image, ordered dependency identities, ordinals and symbols, initializer order, per-image slide and checked fixup actions. Resolve paths inside the guest image store. Dynamic entry requires independent user-mode startup. No raw x0 challenge convention for real apps. |

## Serial protocol for the first integrated run

The starter has a separate five-line `TIROL` hardware check. Only a future `T0` run can satisfy G1. Keep the boot check usable while A08 develops the full protocol.

ASCII lines with LF endings. The runner may accept CRLF. Fields are separated by a single space. Ignore firmware chatter only before the first record. Every record begins with literal T0. No extra untyped serial output after BOOT. For the success sequence substitute the fresh 32 lower-case hex characters for CHALLENGE in each DATA record. User programs write raw bytes. The kernel converts each write into hex only at the serial boundary.

```
T0 BOOT 14
T0 START 1
T0 DATA 1 1 CHALLENGE
T0 EXIT 1 37
T0 START 2
T0 FAULT 2 GUARD
T0 START 3
T0 DATA 3 1 CHALLENGE
T0 EXIT 3 37
T0 CLEAN 0 0
T0 END
```

14 is the page shift. Task numbers here are launch sequence numbers. DATA fields identify launch, descriptor and payload. CLEAN contains signed deltas of live frames and descriptors against the prelaunch baseline. The good payload exits 37 only if both positive getpid results match, write returned 16 and an invalid descriptor correctly reported EBADF. Other tests have separate expected sequences. A panic line, malformed frame, short or stale data, extras, unsupported operation, bad status, timeout or missing END fails the success case. Require independent trap evidence in a diagnostic build as well. A clean guest shutdown or controlled host stop after END must be recorded. Never infer the guest exit code from QEMU's process code.

Failure records (v0 addendum, 2027-01-01, from A08): `T0 PANIC <reason>` where reason is the rest of the line, printable ASCII, at most 120 bytes; any PANIC fails the run. `T0 UNSUPPORTED <launch> <what>` where `what` matches `[0-9a-z_]{1,32}`; for an unknown BSD call it is `bsd_<decimal x16>` (e.g. `bsd_337`). It is emitted even when the guest then handles the error, and it fails the success case. The input page reserved by A01 is at guest physical `0x41000000` (A01 layout manifest; runners pass `--input-addr 0x41000000`).

## Coordination

For the first wave build against these data contracts with local examples. If exact Rust signatures are needed, the coordinator publishes the smallest adapter or shared types after the producers land. No agent owns the shared root. Later profiles may extend the protocol under a new version while retaining v0 regression tests. The synthetic convention and first gate do not require any macOS SDK, disk image, GUI or real Apple hardware.
