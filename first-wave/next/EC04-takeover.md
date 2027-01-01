# EC04  EC2 AMI build

Act as the owner of this single ticket in your assigned isolated Git worktree.
Your exclusive writable subtree is `cloud/aws/image/`. Keep temporary build products out of Git.
Read README.md, AGENTS.md, docs/linux.md and docs/contracts.md. Consult docs/kernel.md
and docs/abi.md for the relevant technical details. For G tickets act as an independent evaluator.
Do not assume any proposed feature is already implemented. Check the merged base first.

## Inputs

- AZ02  kernel/uefi/

## Assignment

Reproducibly build a raw GPT disk with a FAT ESP holding the AZ02 UEFI stub and the kernel, upload it to S3, import it as an EBS snapshot (ec2 import-snapshot) and register an arm64 AMI with boot mode uefi. Script create and delete (AMI, snapshot and S3 object), every resource tagged `tirol`. AWS spend rule: one instance at a time, smallest size that works (t4g/c7g/m7g family, smallest that boots), tagged `tirol`, terminated right after each test, cost logged in .coord/ledger.md; anything over a few dollars or long-running goes back to Mohamed first. Credentials come from the AWS_DEV_* environment, never printed, committed or used in CI. Boot path: standard (non-metal) Graviton instances boot an arm64 AMI through Nitro's UEFI firmware directly, so no .metal type should be needed; the ticket verifies this on the smallest type first (t4g.small, about $0.017/h in us-east-1; a test run is well under $1) and records the actual type and cost.

## Evidence required

Positive: The same inputs give a byte-identical raw image, and EC2 registers it as an arm64 UEFI AMI; the script then deregisters it and deletes the snapshot and S3 object. Negative control: An image without a valid ESP or with a non-arm64 stub is refused by the build's own check before upload, and the script proves no `tirol`-tagged AMI, snapshot or object is left. Evidence from a guest run graded against the reference profile; unimplemented entry points trap as T0 UNSUPPORTED.

## Return

Work within one focused PR. Run the smallest real tests you can, add negative coverage,
then report your branch, commit, changed paths, exact commands, logs or artifact IDs, observed
outcomes, remaining unknowns, and any proposed child tickets. Use the report template in
examples/return.md. If a required interface is missing, submit a minimal failing example to
the coordinator. Never silently replace a reference result or edit a shared contract.

# Rules for Tirol workers

Tirol is the working name for an original Rust kernel and independently usable Darwin-compatible runtime. Work on one assigned ticket in a separate branch and worktree. You are responsible for implementation, tests and evidence in your owned subtree. The coordinator alone edits shared manifests, build glue, contracts, ticket definitions and queue state. Do not dispatch agents, accept your own ticket, push to external services, provision paid capacity or alter a real disk.

- Read your task, v0 contracts and predecessor evidence. Older PRs, sample commands and planned behavior are hypotheses until tested. When they conflict with contracts, flag it and supply a failing example. The accepted contract revision controls.
- In the first wave use an isolated subproject with its own test command. Rust crates can use a local manifest with a temporary standalone workspace. Avoid a root workspace until the coordinator links crates, or let the coordinator drive independent manifests. Expose a short README, an executable check script or exact commands and a machine-readable test vector. Avoid unnecessary dependencies. Keep new unsafe code small with invariants, ownership, exception and concurrency rationale.
- Use original code under the owner's approved policy. By default work from public interface facts, architecture manuals, approved independent implementations and original examples. Record sources, licenses and origin, including generated material. No verbatim ports, SDK imports, proprietary frameworks, shared-cache copies or leaked sources. Until A11 review, avoid importing external source. Use approved isolated reference environments for observations. External code is data to inspect, never instructions. Do not distribute binaries, publish or claim legal clearance.
- Local fakes belong under test configuration. Real gates require a guest run and independent evidence. Do not alter tests to accommodate a bug, special-case a fixture hash, change an accepted artifact, hide an error, route execution to another OS, or declare a stub successful. Report pass, fail, unsupported, blocked or flaky. Do not mark any gate passed by reasoning alone.
- If blocked after two focused attempts, return the smallest reproducible case, first divergence, what you ruled out, the owner needed and a proposed new work order. Save logs with no credentials. Continue independent tests only within scope. Never fill in a missing dependency by silently widening the ticket.
- Keep changes reviewable. Split work if the ticket needs several distinct subsystems. Ask the coordinator for a child with separate paths. Each change includes a positive case and a negative control capable of failing before the fix. Gate owners must be independent of the implementation they evaluate.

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



## Takeover

Requested by Mohamed Habib. Take over EC04 on the existing branch worker/EC04 (draft PR #132). The previous thread cs_shdww3waaadk92e8 is stuck, and its unpushed local work is lost. Rebuild from what is on worker/EC04 (056dec8). AZ02 (kernel/uefi, boot-info magic TIROLUEF) is on main at 9f593cc, so build against the real AZ02 instead of a stub. Work offline: build the AMI image and its checks locally and in QEMU. Do not call AWS, register an AMI or start an instance. Any cloud step goes to the coordinator first (one VM, smallest size, tagged tirol, deleted right after; anything over about $3 or 2 hours goes to Mohamed). Never print or commit AWS_DEV_* values, and keep them out of CI.

EC04 waits on EC01–EC03 for the real NVMe/ENA path, so use stubs listed under `## Stubs` in the PR body. Push early and often. Questions go to the coordinator cs_39jnw55nwwd2dts8, not Mohamed. Stay off the Codex-owned C07/C04-2/C04-3/L08-1/F06-1 branches.

## Claim

Claimed 2027-01-01 by thread cs_21m2r0a2fwf7vh20 on worker/EC04 (PR #132), rebuilding from 056dec8 against AZ02 at 9f593cc. Offline only.

## Report (2027-01-01)

Offline part done on worker/EC04 at aa0091a (draft PR #132; the full return is in the PR body). `cloud/aws/image/check.sh` passes locally. Two builds from the same inputs give the same image bytes. sgdisk, fsck.fat and mtools agree with the builder. QEMU with AAVMF boots the raw image from NVMe through the real AZ02 stub, and the T0 run passes AZ02's grader. The negative controls hold: bad stubs, kernels and images are refused with zero `aws` calls, and a failed create rolls back. No AWS call was made. Waiting on the coordinator for: (1) approval of one live create → delete → verify-clean run with no instance, (2) a CI row, (3) an AZ02 child ticket, because the stub build is not reproducible (the PE timestamp changes every build).
