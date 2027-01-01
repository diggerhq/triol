# Tirol | A parallel plan for a Darwin-compatible kernel

**The first defensible product claim is that a named set of unchanged ARM64 macOS command-line programs produces the same results on a new, independently booted Rust kernel as on a reference Mac.** Begin with a narrow kernel experiment. Make application compatibility a separately measured result. Track the cloud use case separately from desktop hardware.

Tirol is a working name. The starter boots a freestanding ARM64 kernel under QEMU on Linux and contains a separate synthetic Mach-O parser. Run `make verify` from the repository root. The MMU, user tasks and Darwin runtime remain future work. The first gate is open. A01, A05 and A08 have partial implementations, all 12 initial assignments remain available, and no ticket has been auto-accepted. Refer to the task registry for dependencies and exclusive paths, shared contracts for interfaces, and the coordinator brief for operating rules. The first 12 prompts are also ready to copy in `first-wave/`.

## Launch

1. Clone `Tirol.bundle` into an empty directory with `git clone ./Tirol.bundle Tirol`, then run `cd Tirol`. If using the source ZIP, initialize a private repository and commit the baseline. Review AGENTS.md and the Linux setup before dispatch. No network service or paid capacity is required for the planner. Python 3.10+ is sufficient.
2. Give one coordinator COORDINATOR.md. Use one controller working copy for all dispatch commands. Keep its .coord directory private and backed up. In that checkout run the commands below. The output directory must be new.
3. Give each worker its own Git worktree at the same reviewed base, plus one generated prompt. Put the repository URL and commit in the assignment if using remote workers. Do not give all agents a shared dirty checkout.
4. As each predecessor lands, accept it with evidence and immediately fill the free slot. There is no full-wave barrier. The coordinator handles root files and PR ordering. A separate evaluator grades gates.

```sh
python3 dispatch.py check
python3 dispatch.py ready
python3 dispatch.py batch --slots 12 --out ../wave-01
```

If only four slots are available, start A01, A03, A06 and A12 on parallel branches with `batch --slots 4 --only A01 A03 A06 A12 --out ../wave-small`. Put A02, A08, A09 and A11 next in line. The limit refers to live reservations, excluding the coordinator. A single writer manages reservations. The dispatcher does not enforce Git access control, run jobs or authenticate evidence.

## First 12 assignments

| ID | Independent deliverable | Immediate question |
|---|---|---|
| A01 | BootInfo ranges + reproducible QEMU profile | Can we enter EL1 reliably with the required page granule? |
| A02 | Versioned Darwin ABI facts | Which calling and error conventions apply to this build? |
| A03 | Public CLI inventory and holdout | What dependencies does a real unchanged artifact demand? |
| A04 | Original raw Mach-O fixtures | Can we test entry without assuming working dyld? |
| A05 | Image parser conformance and vectors | Can we produce a safe segment plan from bytes? |
| A06 | Host model of VM ownership | Can partial mappings and user copies fail cleanly? |
| A07 | Trap assembly and frame checks | Can we save, classify and resume correct CPU state? |
| A08 | Challenge-based guest verdict runner | Can a stale run or arbitrary guest output look green? |
| A09 | Native reference harness | Can we capture reproducible behavior and detect one wrong byte? |
| A10 | Existing-system comparison | What already runs in PureDarwin and a Linux runtime? |
| A11 | Source and artifact audit | Which inputs may each worker use and ship? |
| A12 | Dynamic link model | Which bindings, fixups and initializers matter? |

A01–A12 can start simultaneously against the v0 contract. A03 inventories a public binary from day one. Actual native execution starts as soon as reference access and artifact review permit. A09 can implement and self-test the runner without a Mac. Local doubles let code progress, but none can count toward a product claim.

## Gates and critical path

| Completion | Required demonstration | What it buys |
|---|---|---|
| G1 | New kernel starts an original synthetic Mach-O at EL0. A good process exits 37, another faults, a fresh one succeeds, with no leaked test resources. | Evidence the kernel execution path works. |
| C06 | A project-controlled dynamic executable actually invokes code in a separate guest dylib and fails correctly without it. | A full loader experiment possible without a Mac. |
| G2 | The unchanged bytes of an ordinary project-owned C executable built on a Mac match that Mac on all assigned cases. | A narrow demonstration of the real target ABI. |
| G3 | Unchanged upstream CLI plus independent unseen project pass meaningful and invalid inputs. | Evidence that compatibility generalizes beyond our own test. |
| D04 | Like-for-like comparison against existing systems for the same artifacts. | Decide whether a custom kernel adds enough value for this service. |
| G4 | A real offline build succeeds, an intentionally broken one fails, artifacts work and jobs stay isolated on the agreed host. | Evidence for one controlled, trusted CI pilot. |
| G5 | One named physical laptop installs on authorized test media, recovers, and runs a selected unchanged GUI app through an actual workflow. | A limited desktop preview, independent of the CI pilot. |

The structural kernel path runs from boot and memory through MMU, real user traps and task mapping, first integrated guest, dynamic startup and then a normal executable. In parallel, measure the target binary and build the reference runner, synthetic dynamic linker and tests. The slower path sets delivery. Use `planning/graph.mmd` for the full dependency diagram. Each gate includes all earlier relevant tests.

Run `python3 planning/selftest.py` in the checkout for a full mock dispatch rehearsal in a temporary copy. The script does not mark real work as accepted.

Only the core path through D04 is enabled initially. F jobs are conditional technical capabilities. P and H jobs represent later pilot and hardware tracks. Use explicit gates so a missing Mac blocks G2, but cannot block G1 or C06. Completing the entire finite list does not imply general Mac compatibility. Expand it from observed unmet dependencies and real hardware results.

## What can be parallelized

Once a feature has a reviewed input contract, a reference result, independent test vectors and clear ownership, give workers disjoint function families. Good examples are file metadata layouts, documented error mappings, small parser variants and a bounded set of imported symbols. The agent that writes a provider should not own the expected outputs. Put extra workers on adversarial cases, independent reproduction and reduction of failures before increasing concurrent writers to a shared component.

**Do not allocate one agent per syscall up front.** Correctness often depends on a shared descriptor table, VM lifetime, Mach right, thread or scheduler. Assign one owner per invariant and several independent test producers. Where an interface is still unsettled, keep the implementation and its first consumer close together. See the risk register and technical notes.

## Engineering decisions and exclusions

- The shortest path to evidence is one guest CPU under QEMU TCG, a freestanding Rust kernel, a small guest-owned runtime and one fixed macOS/arm64 reference profile. Treat 16 KiB pages as a tested target and machine-specific constraints as hypotheses. The bare kernel boots as ELF. Its user processes are Mach-O.
- PureDarwin supplies a baseline experiment. Its firmware, kernel collection, device tree, userspace, libraries and init services may be tightly coupled. A replacement kernel cannot be assumed to boot that root image. Evaluate grafting an open userspace component only after measuring its interfaces and reviewing rights.
- The first user-visible workload is executing an existing Mac CLI. A native SwiftUI application, an iOS environment, Apple services, Xcode, App Store integration and third-party Mac app licenses each have further constraints. Do not put them on a kernel completion checklist.
- There is no assumed completion date. Review the first traces and import inventories before estimating. After the first two integrations, use observed task duration, queue wait and failure rates by work type to estimate the longest remaining dependency path. Give research items an experiment budget and a decision, never an invented fixed delivery date.

## Guide to this document

Start with Linux setup and the language decision. The coordinator brief, worker rules,
contracts, risk register, kernel and userspace notes, all work orders and sources follow.
Repository paths and commands refer to the checkout from Tirol.bundle or the source ZIP.
All gate and acceptance criteria below describe work to be demonstrated.

---

# Linux development and CI

Build and run the kernel on ordinary x86-64 Linux. QEMU system emulation supplies a virtual ARM64 board. Linux stays on the host and Tirol owns the guest exception vectors and serial port. No macOS guest is involved. The same setup can run inside an unprivileged CI job with the QEMU binary and sufficient memory and CPU time.

## Execution lanes

| Lane | What runs | What the result establishes |
|---|---|---|
| Any developer Linux host | Native tests for the device tree, Mach-O validation, boot runner and dispatch queue | Fast feedback on portable code. Still cross-check both Rust crates for the target. |
| x86-64 Linux with QEMU TCG | ARM64 ELF on one virtual CPU with emulated hardware | Early boot, then synthetic G1 and C06 tests as they become available. No KVM, nested virtualization or Apple hardware required. |
| ARM64 Linux with KVM, later | Same guest on a compatible ARM host with hardware acceleration | A separate performance and isolation experiment. Recheck exception level, CPU features, granule, memory map and all test outcomes before comparing speed. |
| Authorized reference Mac | A frozen native build and unchanged target CLI with the same inputs as Tirol | Comparison evidence for G2 and G3. Check the terms for each tool and binary. Keep Apple SDKs and frameworks off the Linux starter. |
| Selected physical laptop, later | Firmware handoff, storage, display, input, power management, install and recovery | Physical hardware evidence for G5. QEMU virt does not model a commodity laptop. An x86 laptop also needs another ISA port or translation to run ARM64 workloads. |

## Set up a builder

Use Linux, Python 3.10 or newer, GNU Make, Git, a native C toolchain for host builds and [rustup](https://rustup.rs/). On Ubuntu 24.04 install the packages below. Other distributions should supply `qemu-system-aarch64` with a `virt-8.2` machine. Run these commands from the repository root once rustup is on PATH.

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends build-essential git python3 qemu-system-arm
rustup toolchain install 1.90.0 --profile minimal --component rustfmt --target aarch64-unknown-none-softfloat
make doctor
qemu-system-aarch64 -machine help | grep -F virt-8.2
make verify
```

The Makefile uses locked, offline Cargo builds once the toolchain is installed. The linker ships with Rust. The default guest uses 512 MiB RAM. The normal runner never requests a network interface, writable disk, host mounts or access to `/dev/kvm`. No Mac, Xcode, cross-GCC, GUI, Docker daemon or Nix installation is needed for the starter.

**Reproduction profile.** The starter was exercised on x86-64 Linux with Rust 1.90.0, Python 3.12.16, QEMU 10.0.13 from Debian, the versioned `virt-8.2` board, TCG and `-cpu max`. The board version and the emulator release are separate. A distro package can change the modeled CPU even with the same board name. The included GitHub Actions workflow is a portable smoke check. Lock the CI image digest and package revisions for formal gate evidence. Capture `make doctor`, the command, the kernel hash and the transcript on each builder.

## Daily loop

- A parser or boot-library edit can run `make test` with no guest. Run `make check` for the freestanding target.
- For a kernel edit use `make boot`. The ELF lives at `build/kernel/aarch64-unknown-none-softfloat/debug/tirol-boot`. On a healthy run the host observes the device-tree size and page capability before stopping the waiting guest.
- For integration run `make smoke`. Expect READY at 256 and 512 MiB, PANIC for a separate forced-panic build and FAIL GRANULE on an emulated Cortex-A53. That final failure is a required negative control. See `docs/evidence/smoke.txt`.
- Before a merge use `make verify`. The synthetic planning rehearsal runs in a temporary checkout and never accepts real tickets. The GitHub Actions job executes the local commands without a privileged runner.
- If machine selection fails, check `qemu-system-aarch64 -machine help`. For exploration use `TIROL_MACHINE=virt make boot`. Treat the result as a different profile. Override the executable with `QEMU=/path/to/qemu-system-aarch64 make boot`.
- The runner times out after ten seconds and bounds both serial and diagnostic output. A manual QEMU command keeps waiting after READY. For instruction debugging, add `-S -gdb tcp:127.0.0.1:1234` to the manual command on an isolated machine and attach a suitable debugger to the paused guest. Keep the debugger port private.

## Parallel agent setup

The coordinator starts from one clean clone. For the initial 12 reservations run the following once in Bash. The destination directory and branches must be new. Each task gets an independent checkout and local incremental build directory.

```sh
set -eu
base=$(git rev-parse HEAD)
python3 dispatch.py batch --slots 12 --out ../wave-01
for prompt in ../wave-01/*.md; do
    id=$(basename "$prompt" .md)
    git worktree add -b "worker/$id" "../tirol-$id" "$base"
done
```

Send each worker its matching prompt and worktree. To start only four agents, replace the batch line with `python3 dispatch.py batch --slots 4 --only A01 A03 A06 A12 --out ../wave-01`. Use one controller for reservations. Reuse the same worktree for subsequent edits to keep incremental builds warm. If setup is interrupted, inspect `git worktree list` and `python3 dispatch.py status` before continuing. The dispatcher does not enforce filesystem access controls.

## What still needs evidence

A01 must hand off reserved ranges and a challenge page. A05 must publish independent validation vectors. A08 must implement the integrated T0 protocol and reject stale challenges. None of these tasks can pass on the five boot records alone. G1 needs real EL0 transitions, separate address spaces, controlled faults, process cleanup and an independent replay. G2 needs the same executable bytes on a reference Mac. P04 moves acceleration, latency and isolation tests onto compatible ARM64 hardware.

Technical references include the [QEMU Arm virt manual](https://www.qemu.org/docs/master/system/arm/virt.html), [system emulation overview](https://www.qemu.org/docs/master/system/introduction.html), [Rust freestanding target notes](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) and [Ubuntu package details](https://packages.ubuntu.com/noble/qemu-system-arm).

---

# Language decision and build latency

Use stable Rust with `no_std` for the kernel, small AArch64 assembly routines for CPU entry and Python for host orchestration. Keep the kernel ABI explicit. A new language can participate in a separate tool or prototype without changing the boot and VM contracts.

## Why Rust is the default

[Rust provides a bare-metal ARM64 target](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) with a soft-float calling convention. The prototype builds with a stock compiler, its bundled linker and our own linker script. Safe Rust handles image and device-tree parsing. Hardware access uses narrowly scoped unsafe operations. Memory mappings, aliasing, interrupt lifetimes and assembly boundaries still require review. Deliberately defer SIMD and floating-point context handling.

The candidate evaluated here is [Anomaly's Blood](https://github.com/anomalyco/blood). Its maintainers describe it as early pre-alpha and identify gaps in ownership checking. Its [documented targets](https://github.com/anomalyco/blood/blob/dev/docs/targets.md) include several hosted ARM64 environments. I found no supported freestanding ARM64 kernel target in that list. A Linux ARM64 executable normally expects an operating system to exist. Tirol has to start before any such environment exists.

Blood's fast incremental checker is relevant for agent feedback. Kernel work also needs object generation, linking, guest startup and an observable result. In the project's [provisional compile-scale measurements](https://github.com/anomalyco/blood-benchmarks), one synthetic leaf-body change took 77.84 ms to check in Blood and 541.2 ms with Cargo. The related development builds took 9,480 ms and 742.9 ms respectively. These are small samples of a synthetic million-line workload with differing build settings. They cannot predict Tirol's performance. No Blood port was built for this comparison.

## Baseline from the actual repository

Run `make bench RUNS=20`. The script copies just `kernel/boot` into a temporary directory, uses a fresh target directory and times a clean debug build. After an initial boot it alternates an unchanged Cargo build with a real edit to a serial string, a debug build and a new QEMU process. The harness checks the new marker each time, so a stale ELF fails. The complete loop includes stopping the waiting guest. Toolchain installation and host unit tests are excluded.

| Measurement | x86-64 Linux, Rust 1.90.0, QEMU 10.0.13 |
|---|---:|
| Clean boot crate build, one sample | 1,692 ms |
| Warm unchanged build, median of 20 | 64 ms |
| Single-line edit through link, median of 20 | 230 ms |
| Same edit through verified serial output and shutdown, median of 20 | 325 ms |

See `docs/evidence/boot-bench.json` for raw samples. These figures cover the tiny dependency-free boot crate on one host. The image parser is separate. Expect different times for a larger kernel, shared interface edits or a heavily subscribed runner. The table reports observations, never a CI timing threshold.

## Keep the loop fast as the project grows

1. Separate independently testable logic from board-specific startup. Keep a small dependency graph, one build directory per agent worktree and a stable crate boundary around shared types. Avoid generators that touch unrelated files every build.
2. Keep [development incremental compilation](https://doc.rust-lang.org/cargo/reference/profiles.html#dev) enabled. Use `make check` for target feedback and `make boot` for the linked kernel. Run the full suite at integration. Time clean builds, local edits and high-fanout changes separately.
3. At G1, add timed edits to the mapper and trap handler. At C06 include the loader. Track median and tail latency on one named builder with the same cache policy. Use Cargo timings to identify expensive crates before changing the toolchain.
4. If comparing Blood, start with a separate host-side image inspector. Before reconsidering the kernel, require a reproducible bare-metal ELF, linker and assembly integration, a runtime dependency audit, passing boot and fault tests, and a faster equivalent edit-to-guest benchmark. Measure ownership diagnostics and debugging quality alongside speed.

---

# Coordinator assignment

You own the integration branch, shared interfaces, build manifests, CI, dependency queue and decision log. Your mission is to prove or falsify the gates in ROADMAP.md. This project is scoped to a new Rust kernel. Preserve that objective even if a comparator already performs well. Report the separate CI product decision honestly.

## First operating cycle

1. Read README.md, ROADMAP.md, docs/linux.md, AGENTS.md, docs/contracts.md and docs/risks.md. Confirm a clean Git baseline. Pin each branch to the latest accepted base that contains its dependencies. Record access to Linux, QEMU, LLVM, Rust, Nix, an authorized Mac for reference and later an ARM KVM machine. Do not block the synthetic work if a different lane lacks equipment.
2. Validate the graph and reserve a batch with dispatch.py. If compatible with the user's agent environment, create one worktree per reserved ID. The following example assumes an already committed private repository and a fresh branch.
   ```sh
   git worktree add -b worker/A01 ../tirol-A01 HEAD
   ```
   Hand off the matching prompt and checkout. Keep a ledger of owner, base, start time, checkpoint and last evidence in .coord/. No automatic remote launch occurs.
3. Ask for the first checkpoint as soon as each worker has a sample input and executable test, or after two failed attempts. Prioritize A01 platform findings, A02 ABI evidence, A03 import inventory, A11 permissions and A12 dynamic assumptions. Timebox a discovery to one working session. A negative result can finish research when the ticket allows it. It cannot pass an implementation gate.
4. Merge small changes continuously. Check paths with `git diff --name-only BASE...HEAD` using the actual base. Reject changes outside the owned subtree. Verify citations, artifacts and tests. No independent evaluator may be the implementation author. Never mark a task accepted just to unblock another. Rebase dependent branches when a producer changes a contract.
5. Reproduce results from the merged commit in a clean checkout. Independently run the failure case. Record the immutable merge hash and evidence. For example, assuming A01 passes and your review log exists, run
   ```sh
   python3 dispatch.py accept A01 --commit "$(git rev-parse HEAD)" --evidence ../evidence/A01.md
   python3 dispatch.py ready
   python3 dispatch.py status
   ```
   The script records your approval. It cannot check the files or your technical judgment. Use `release A01` for a failed or abandoned reservation. Use `reopen A01` to invalidate a merged task and its accepted descendants after first stopping and releasing affected active jobs. Reopening changes state only, without undoing Git history.
6. Call `batch` again with a fresh output directory and the same overall slot count as soon as work becomes ready. Use `--only B01` to prioritize specific ready IDs. Keep one live integration owner and, when needed, one evaluator slot outside the worker budget. Use a single controller's .coord/state.json across the project. Back it up after each merge. The lock protects only that single filesystem. Inspect interrupted calls before deleting a stale lock.

## Breaking up discoveries

A first divergence is a ticket generator. Example: if C07 fails in a compiler-generated stack guard import, do not let the native integrator edit the C provider, change compiler flags to hide the import or fake its return. Reduce to a real invocation. Record the expected behavior and ownership. Route it to an existing provider or a dedicated child path. Add a regression test using the original binary in both cases.

Run `python3 dispatch.py enable F03` for an optional work order and its prerequisites. The same pattern works for G4 or G5 when those efforts are authorized. Enabling does not automatically add a dependency from a blocked task. To make one mandatory, release the blocked reservation and add the prerequisite ID to its `needs` in planning/tasks.json. Reopen first if already accepted. If a later feature depends on the very gate it is blocking, factor out a smaller child with earlier dependencies. Never waive the gate or add a cycle.

For new work orders copy examples/new-task.json into the registry array with a new ID, exclusive path, evidence and predecessor list. Use track `core` for required work or `feature` for opt-in work. Run `python3 dispatch.py check`, regenerate the graph via `python3 planning/graph.py` and refresh PLAN.md and the prompts via `python3 tools/render_plan.py`, review the change and commit before dispatch. For fixes inside a previously accepted path, reuse its ticket via reopen, or let its owner integrate an independently developed adapter. Keep changed shared interfaces at a new explicit contract version. Before accepting any producer, compare its test vector with the contract and one consumer. The bundled first-wave prompts are a snapshot. Regenerate live prompts after contract edits.

## Dashboard and stop rules

At each integration report the current gate, artifacts tested, native/guest results, open blockers by first cause, queue age, test flake count, implementation PRs waiting for review, and time spent on the longest unresolved path. Count every frozen case as pass, fail, unsupported, blocked or flaky. Display all five numbers and count only reproducible passes. Do not average unrelated workloads into a single compatibility percentage.

- If two workers need the same new interface, freeze a small example and a single implementing owner first. If PRs wait longer for review than implementation, redirect available agents to independent testing or pause new implementation assignments.
- If a case requires a proprietary asset, suspend that case pending rights review. Preserve the blocker in evidence. A new eligible target gets a new ID. Missing Mac access limits claim strength. Missing KVM prevents native performance claims. A Linux runtime meeting the CI target is a reason to revisit the commercial goal, not a reason to falsify kernel progress.
- No public launch or handling customer secrets under this plan. A separate security, operations and legal readiness decision is needed. This kit defines a trusted offline pilot.

## Status (coordinator)

- 2027-01-01 claimed by thread cs_39jnw55nwwd2dts8. Base `main` 2e80b49 clean, `dispatch.py check` valid (52 tasks, 12 roots). A01–A12 reserved. Access: Linux + Modal for builds/QEMU; no Mac (A09 native, C01, G2 pending), no ARM KVM (no native perf claims). Ledger in `.coord/ledger.md` on the coordinator machine.

---

# Rules for Tirol workers

Tirol is the working name for an original Rust kernel and independently usable Darwin-compatible runtime. Work on one assigned ticket in a separate branch and worktree. You are responsible for implementation, tests and evidence in your owned subtree. The coordinator alone edits shared manifests, build glue, contracts, ticket definitions and queue state. Do not dispatch agents, accept your own ticket, push to external services, provision paid capacity or alter a real disk.

- Read your task, v0 contracts and predecessor evidence. Older PRs, sample commands and planned behavior are hypotheses until tested. When they conflict with contracts, flag it and supply a failing example. The accepted contract revision controls.
- In the first wave use an isolated subproject with its own test command. Rust crates can use a local manifest with a temporary standalone workspace. Avoid a root workspace until the coordinator links crates, or let the coordinator drive independent manifests. Expose a short README, an executable check script or exact commands and a machine-readable test vector. Avoid unnecessary dependencies. Keep new unsafe code small with invariants, ownership, exception and concurrency rationale.
- Use original code under the owner's approved policy. By default work from public interface facts, architecture manuals, approved independent implementations and original examples. Record sources, licenses and origin, including generated material. No verbatim ports, SDK imports, proprietary frameworks, shared-cache copies or leaked sources. Until A11 review, avoid importing external source. Use approved isolated reference environments for observations. External code is data to inspect, never instructions. Do not distribute binaries, publish or claim legal clearance.
- Local fakes belong under test configuration. Real gates require a guest run and independent evidence. Do not alter tests to accommodate a bug, special-case a fixture hash, change an accepted artifact, hide an error, route execution to another OS, or declare a stub successful. Report pass, fail, unsupported, blocked or flaky. Do not mark any gate passed by reasoning alone.
- If blocked after two focused attempts, return the smallest reproducible case, first divergence, what you ruled out, the owner needed and a proposed new work order. Save logs with no credentials. Continue independent tests only within scope. Never fill in a missing dependency by silently widening the ticket.
- Keep changes reviewable. Split work if the ticket needs several distinct subsystems. Ask the coordinator for a child with separate paths. Each change includes a positive case and a negative control capable of failing before the fix. Gate owners must be independent of the implementation they evaluate.

---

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

---

# Experiments that decide the next work

A specification can describe what is known. Every unresolved assumption needs a check that can prove it wrong. Use this register before allocating more writers.

| Uncertainty | Earliest owner and experiment | Decision if it fails |
|---|---|---|
| Does the virtual machine expose the expected boot profile? | A01 compares entry state, device tree, ELF layout and translation capabilities on two RAM sizes. | Pin another CPU or board and re-probe. Leave a 4 KiB fallback separate. |
| What does an ordinary executable really require before main? | A03 and A12 inspect load commands, CPU subtype, runtime metadata, fixups, imported symbols and transitive libraries before kernel work catches up. C01 repeats this for an ordinary Mac build. | Slice the first missing requirement into a small loader or library test. Freeze the actual artifact and keep unsupported features visible. |
| Can open Darwin userspace be transplanted? | A10 captures a baseline boot and identifies its loader, init, commpage, syscall, services and filesystem assumptions. | Treat it as a comparator only. Build the smallest independent guest library and loader for measured imports. |
| Is published behavior complete? | A02 compares source facts, manual pages and actual reference outcomes. A09 constructs independent positive and negative controls. | Version the observed behavior by OS and CPU. A source-only fact is provisional. Where data is missing label the claim unverified. |
| Can a public kernel test build in our environment? | A09 tries one approved example and audits header and harness requirements. | Write an original black-box probe for the public behavior. Do not make an internal SDK a prerequisite. |
| Can the reference and guest compare the same bytes? | A11 audits fixture rights. C01 and D01 store exact executable digests and outputs for matching inputs. | Block the relevant gate, keep synthetic work running, record exclusions and get a separately approved fixture. |
| Does the implementation generalize? | Independent G2 and G3 evaluators hold back input variants and a second project. Compare data, errors and effects. | Diagnose the earliest cause, add a regression and rotate the holdout. Reject per-binary hacks. |
| Are concurrency and lifetime correct? | F03, F04 and F07 test a finite schedule model and repeat real guest runs with recorded seeds. | Reproduce with one CPU and controlled events. Add SMP only under new tests for memory ordering, shootdowns and scheduling. |
| Does the custom kernel improve CI? | D02 and D04 measure existing runtimes against the same artifacts. P03–P04 run a real build with a broken control and a second hardware profile. | If existing systems already suffice, separate the kernel research goal from the service timeline. If Apple-only build steps dominate, quantify remaining Apple-host minutes. |
| Can a real laptop work? | H01 inventories one board, recovery, firmware, console and boot from removable media. | Change target with evidence. Give each driver an owner after verified board discovery. Do not extrapolate from VirtIO. |
| Can customers safely use it? | P04 inspects isolation boundaries and job lifecycle, separately from compatibility. | Keep trusted workloads only. Require independent review and operations readiness before expanding the trust boundary. |

## Example of how to split a real problem

Suppose an unchanged CLI opens a file, gets the right bytes and still exits unsuccessfully. The first difference could be data returned by a metadata operation. Freeze an input directory and native observations. Give one agent a minimal user program and golden output. Give another the binary layout and an independent offset test. Give the filesystem owner the actual state transition and a separate evaluator the original case. Join on bytes and side effects. Release more work only after the first divergence moves or disappears. If the real cause was an earlier wrong errno, preserve the failing case and change scope.

## Where brute force helps

Generate layout vectors, port small documented calls after policy review, build positive and negative fixtures independently, reduce failing examples and run large regression matrices. Protect the shared invariants of a descriptor table, address space, object lifetime, rights transfer and runtime initialization with one responsible owner each. Agreement between two agents reading the same mistaken assumption is not independent validation.

## Limits of this roadmap

The plan covers a bounded kernel, guest runtime, third-party CLI validation, CI pilot and selected desktop experiment. The general application problem is open-ended. Model a future iOS effort as a separate profile with its own eligible binaries, UIKit and services, evidence, legal review and exit criteria. Neither a successful macOS guest nor an ARM64 processor establishes iOS compatibility. Access to Apple-controlled distribution and services is outside these gates.

---

# Kernel engineering plan

## What the first integrated user-mode run must prove

Run one original thin AArch64 Mach-O payload in unprivileged EL0 under a new Rust kernel. It obtains its process ID, writes a challenge supplied at boot, checks an invalid descriptor error, and exits with status 37. A second payload intentionally faults. The kernel must terminate that process, free its mappings, and successfully launch a known-good payload again. The host validates the ordered transcript and exact guest statuses.

This is a **synthetic bootstrap test**. A hand-built file using `LC_UNIXTHREAD` and direct system calls may be unacceptable to macOS. It proves a specific execution path in the new system. Record native Mac compatibility only for a separately validated, unchanged binary that exercises real dependency loading.

## Freeze the test platform

Use one pinned Linux builder, Rust version and QEMU version with a named versioned `virt` machine. Build a freestanding ELF kernel with a linker script, panic abort and `aarch64-unknown-none-softfloat`. Keep assembly limited to entry, exception handling, register access and the minimum architecture primitives. Choose one CPU and one vCPU. TCG provides a common starting point for developers on different hosts. Run `make kernel` from the repository root, then use this invocation for a manual boot. The automated `make boot` stops QEMU on the serial verdict.

```sh
qemu-system-aarch64 \
  -machine virt-8.2,gic-version=3,virtualization=off,secure=off \
  -accel tcg -cpu max -smp 1 -m 512M \
  -display none -monitor none -serial stdio -nic none -no-reboot \
  -kernel build/kernel/aarch64-unknown-none-softfloat/debug/tirol-boot
```

This command reached READY with QEMU 10.0.13 on x86-64 Linux. The guest waits after its last record. Confirm the machine and CPU on the chosen package. Record the exact QEMU build because `max` can change. Check the advertised 16 KiB translation granule before enabling the MMU. Prefer 16 KiB for the first ARM64 profile. An unsupported configuration must report the mismatch, with any 4 KiB experiment tagged as a distinct profile. Keep page arithmetic parameterized. Test a named CPU separately before relying on an instruction set available only in the emulator.

Under QEMU's bare-metal ELF convention, the device tree begins at RAM base `0x40000000`. Reserve it, load the kernel above it and check the ELF program headers for collisions. Locate the console using that tree. The non-ELF Linux boot convention passes the tree differently. Keep the user fixture as embedded **data** for now. A runner can inject a per-run challenge into a separate reserved RAM address via QEMU's generic loader, without setting the CPU's PC. Exclude this page from allocation. Use test inputs only, with no host mounts, credentials or network.

## Handoffs that enable concurrent development

The integrator owns the small shared contract and top-level wiring. Freeze types and example test vectors first. Version contracts when a breaking change is necessary. Each owner develops against a local fake or sample bytes. No fake may be selected in a gate build.

| Owner | Receives | Returns | Independent evidence |
|---|---|---|---|
| Boot | ELF symbols, device tree | RAM and reserved ranges, console, entry EL, CPU features | Boot log plus two RAM sizes |
| VM | Physical ranges, virtual layout | Owned address space with map, copy, protect, unmap, destroy | Host page model, allocation failure at each step |
| Exceptions | Trap-frame layout and entry context | Typed user SVC, fault, or kernel panic | Assembly offset assertions and tiny EL0 probe |
| Image parser | Borrowed file bytes and profile | Bounded validated segment plan, entry PC | Host parser tests plus LLVM inspection |
| Darwin adapter | Saved register frame and task handles | Return registers and flags, terminate, or unsupported | ABI vectors with fake user memory and file descriptors |
| Fixture author | Frozen launch and result conventions | Independent Mach-O bytes, source, build recipe, expected results | Disassembly, two noisy inputs and a fault case |
| Runner | Guest executable, case ID, expected results | Transcript, verdict, build IDs, command and elapsed time | Recorded positive and corrupted transcripts |

For the first mapping API, a segment plan holds file offset, initialized length, virtual address, memory length and R/W/X permissions. All on-disk integers are decoded explicitly. Map only after validating the entire plan. A task holds a PID, an address-space handle and descriptor table. A saved CPU context preserves x0–x30, SP_EL0, ELR_EL1 and SPSR_EL1, with exception diagnostics captured separately. Assert offsets in both assembly and Rust. Zero unused initial registers and control privileged state in the kernel.

## What each owner must test

**Boot.** Set a 16-byte-aligned kernel stack, initialize BSS, install vectors, verify or normalize the entry exception level and emit a structured boot record via polled PL011. Check tree bounds before traversing. Install a last-resort panic path independent of heap allocation. Fail closed on unexpected entry state.

**Virtual memory.** Reserve the kernel, boot tables, payload, stacks and device ranges. Use a bounded frame allocator with explicit ownership. Separate privileged mappings from user text, data and stack. Protect code against writes, deny executable data, keep MMIO privileged and leave a stack guard unmapped. Exercise zero-filled tails, two-page copies, address overflow, rollback, cache synchronization before executing newly copied instructions, and translation invalidation before frame reuse.

**Exception entry.** Reach EL0 first with a tiny raw instruction sequence so VM bring-up can proceed before the parser lands. Confirm SVC originates from EL0, saved PC returns to the correct instruction, register sentinels survive and a user fault can unwind to the supervisor. Test user access to a privileged page, executing stack data and a guard-page fault. Unexpected kernel faults fail the entire run. Defer FP/SIMD workloads until context handling is deliberately implemented and tested.

**Image and fixtures.** Generate an original arm64 `MH_EXECUTE` with page-aligned `LC_SEGMENT_64` regions, a single `LC_UNIXTHREAD` and no dynamic dependencies. A small byte packer plus assembled machine code is sufficient. Check all relocations were resolved and inspect the product with an independent Mach-O reader. Reject wrong CPUs, truncated commands, overflowing ranges, overlapping page permissions, file lengths larger than memory lengths, an entry outside executable memory and unhandled mandatory commands. Reject dynamic files explicitly in this mode. Keep the fixture writer independent of the loader library.

**Darwin adapter.** Pin syscall conventions to a named reference revision. Document the trap selector, syscall register, arguments, return registers, carry flag, errno values and unsupported behavior. Exercise `getpid`, `write` and `exit`. Verify a positive stable PID, exact byte counts, invalid descriptor, invalid user buffer and a zero-length case with a valid pointer. Route all user reads through checked copy operations. Keep diagnostics separate from escaped guest output.

## Integration sequence and stop conditions

1. Boot, verify translation granule and observe a deliberate kernel panic in a dedicated negative run.
2. Enable the MMU and run the raw EL0 probe. Prove the guard and privileged-page checks before integrating the image loader.
3. Substitute the parsed payload. Run the valid, invalid and recovery sequence within one boot. Compare live frame and descriptor counts before and after each process. Repeat with a different challenge without relinking.
4. Require the runner to reject a timeout, missing terminal record, forged output, wrong exit code and unexpected panic. Pass only after ten consecutive clean cold boots under the pinned profile and a replay on a second builder. These thresholds are initial quality targets.
5. For the next gate, inventory a real redistributable arm64 command-line binary. List imports, entry convention, fixup format, startup assumptions and dependencies before allocating implementation work. A separate dynamic-loading experiment can start on day one. Test an original executable plus a separate real dylib, resolve a symbol and run its initializer. Remove the library and verify a controlled failure. Then try the unchanged external binary.

No scheduler, disk, network, Mach server, desktop or physical device driver blocks the first gate. Add those capabilities as requirements emerge. A real toolchain may immediately expose dependencies on thread-local storage, commpage data, Mach ports, work queues or system services. Split such failures into minimal reproducible probes. Never count a fabricated success response as compatibility.

## Primary technical references

- [QEMU Arm virt platform and boot conventions](https://www.qemu.org/docs/master/system/arm/virt.html)
- [QEMU generic loader](https://www.qemu.org/docs/master/system/generic-loader.html)
- [Rust bare-metal AArch64 targets](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html)
- [Apple Mach-O structures](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h) and [BSD syscall definitions](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/syscalls.master). The specification owner should pin approved inputs to immutable revisions and document provenance.

---

# Darwin binary compatibility and validation

Run a frozen, legally usable arm64 macOS executable unchanged on the new kernel, compare its behavior with a Mac, and document precisely which dependencies were implemented. Make missing features visible. The first boot proof establishes a much smaller result.

## Set one target

Use one vCPU, QEMU AArch64 `virt` under TCG, a freestanding ELF kernel and a separate little-endian, thin arm64 Mach-O guest executable. Check support for the chosen 16 KiB translation granule before entering userspace. Use non-arm64e macOS binaries. Initially exclude universal containers, iOS and Simulator platforms, authenticated pointer fixups, Objective-C, Swift, GUI frameworks and Apple services. Make each extension a separately testable change.

Pin one authorized Apple-silicon reference machine's macOS product version and build, CPU, toolchain, deployment target, page size, and corresponding public source revisions. Record mismatches between published sources and observed behavior. Pin QEMU, compiler, linker and guest runtime independently. Keep platform availability, target minimum OS and actual reference OS as three separate fields. The reference can be remote. Without Mac access, continue synthetic tests and report reference comparisons as **blocked**.

## Work that can start independently

| Owner | Deliverable | First test without a running kernel |
|---|---|---|
| ABI curator | Versioned manifest of supported entry modes, CPU subtypes, register and error conventions, numeric constants and evidence per claim | Reject an unversioned record, unknown target or conflicting field. |
| Fixture author | SDK-free raw-entry image generator, source, recipe, hash and disassembly. Separately prepare a conventional dynamic CLI on a Mac. | Inspect both independently using LLVM tooling. Verify file types, platform, CPU, segments, entry mode, imports and fixups. |
| Image parser author | Bounded parser that emits a mapping plan without allocating guest memory | Compare fixtures with the independent tool's report. Test truncation, overflow, overlap and wrong platform. |
| Runtime author | Standalone user-mode binding and relocation engine plus a small guest-owned library exporting the required C functions | Use a fake address space and two synthetic library layouts. A missing required symbol must stop launch. |
| Differential-test owner | Manifest, Mac capture runner, guest adapter, comparison rules and failure classification | Replay two saved output records. The comparator must detect one wrong byte, an incorrect exit code and an omitted event. |

Give each owner a separate directory and branch. The integrator owns shared contract versions. A revision request includes a failing example, the proposed rule, impacted consumers and a migration plan. Tests and descriptors can use an in-memory address space while page-table work proceeds.

## Kernels, loaders and tests exchange explicit artifacts

- **Fixture manifest** — Record case ID, fixture hash, source and redistribution rights, target tuple, original compiler invocation, command line, input bytes, environment allowlist, expected outcome and any normalization. Perform corpus intake before assigning implementations. Never choose a new binary silently to make an old case pass.
- **Mapping plan** — Include CPU and platform, image kind, entry variant, per-segment file range, virtual range, zero-fill length, initial/maximum permissions, reserved ranges and interpreter requests. All sizes use explicit widths. Distinguish file offsets from virtual addresses. Bound command counts and lengths, verify arithmetic and containment, and reject incompatible permissions after page rounding. Retain a typed unsupported reason. Fail before committing an invalid address space.
- **Kernel handoff** — For the raw proof, the kernel validates the entry PC, supplies a guarded stack and creates the permitted EL0 register state. For a dynamic binary, enter the project-owned user-mode loader. Give it mapped images or read-only capabilities, the main image address, slide, arguments, environment and auxiliary values through a versioned internal contract. Never honor an interpreter path as a host filesystem path.
- **Runner evidence** — Record exact artifact and runtime hashes, input ID, implementation revision, reference build, outcome, stdout/stderr bytes, filesystem deltas where relevant, timeout and the first divergence. Keep kernel diagnostics separate from application output. Guest text cannot certify success by printing a marker.

## Prove progressively stronger claims

### Controlled raw-entry proof

Use an intentionally constructed `MH_EXECUTE` image with a validated `LC_UNIXTHREAD` PC, no dynamic linker, and no system library dependency. Generate the image independently of the parser. Do not require a modern Apple linker to support statically linked user programs. Inspect the resulting bytes, including the register state flavor and count. Kernel policy owns privilege state and stack selection.

Execute from EL0. Call `getpid` twice, validate a consistent positive result, call `write` with a boot-supplied challenge in a user buffer, check the byte count, then `exit` with status 37. Exercise a second input that changes the output. Test an invalid descriptor, a wholly unmapped nonempty buffer and an unsupported request in separate cases. Match the agreed Darwin error path for implemented calls. Keep project-defined unsupported behavior labeled. Require evidence of the lower-EL trap and actual process termination. Run a valid process, a faulting process, and a second valid process in one boot to check cleanup. This proves a controlled instruction, mapping and syscall path. It makes no claim that the fixture is an ordinary macOS application.

### Controlled dynamic CLI

Build a tiny project-owned C program on a licensed Mac using normal dynamic linking, without rewriting its load commands or stripping dependencies to fit the guest. Use only self-authored code and approved artifacts in the guest. Capture its behavior natively before porting. Start with input-dependent output, a nonzero return path and an error case. Freeze its bytes. Inspect the binary's actual imports and metadata, including any compiler-inserted dependencies, before committing to a loader subset.

For `LC_MAIN`, the entry offset identifies the program entry in the executable's text mapping. A dynamic loader must prepare the runtime and call the entry with the correct calling convention. A raw jump from kernel entry does not satisfy that contract. Validate dependencies, reexports and ordinals as exercised. Support the observed rebase/bind or chained-fixup encoding, apply final protections and run required initializers in order. Reject unsupported required features. Resolve the observed system-library install name to a guest-owned provider with real implementations. Convert syscall-level failures to the library's return and errno conventions. Test stack alignment, reserved registers, red-zone preservation across traps, argv termination, zero-filled data and return-to-exit handling. Exercise alternate slides when supporting PIE.

Test the exact same executable on both systems with empty, ordinary, long and non-ASCII inputs as applicable. Verify bytes, status and error behavior. Include a second deliberately missing dependency case. A reproducible closed subset can pass while general dyld compatibility remains incomplete.

### Independent, unmodified application

Have a separate evaluator choose an existing small, permissively distributed arm64 macOS CLI built outside this project. Record its upstream release, original hash, license, exact dependency inventory and native reference results. Decide eligibility before starting work. Retain the original payload intact throughout. Packaging an unchanged binary with replacement system libraries is allowed in this experiment. Patching imports, rebuilding for the guest, dispatching by executable hash or forwarding execution to another OS invalidates this claim.

Run a held-out set of valid and invalid inputs, including at least one real file transformation where applicable. Trace every required guest dependency and mark unresolved stubs as failures. Never copy Apple's proprietary shared cache, SDK or system frameworks into the guest. If the selected CLI requires unavailable runtime services, publish the blocker and open targeted work orders. Keep the case in the denominator.

## Decide what to implement next

Group failures by first cause, such as unsupported image feature, missing symbol, startup convention, wrong structure layout, wrong errno, fault, deadlock or unexpected filesystem behavior. Preserve failing inputs. Record pass, fail, unsupported, blocked and flaky outcomes separately. Compare PID relationships instead of numeric PIDs. Use event-order constraints for concurrency and exact bytes for deterministic outputs. Preapprove normalization rules independently of the implementation.

Expand in order of measured impact. Examples include thread-local storage and pthreads, Darwin file metadata, process spawning and signals, virtual memory, Mach port rights and messages, event queues, work queues and service discovery. Each addition needs observable behavior, negative cases and a rerun of all prior gates. A claimed CI workload needs a whole build-and-test job, including subprocesses and a deliberately broken build the guest correctly rejects. A single passing binary establishes compatibility with that binary and test matrix only.

## Primary references to pin before implementing

- [Apple arm64 calling conventions](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms) and [Mach-O definitions](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h).
- [XNU image loading](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/mach_loader.c), [arm64 exception handling](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/arm64/sleh.c) and [BSD syscall table](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/syscalls.master).
- [Dynamic loader startup](https://github.com/apple-oss-distributions/dyld/blob/main/dyld/dyldMain.cpp) and [chained fixup structures](https://github.com/apple-oss-distributions/dyld/blob/main/include/mach-o/fixup-chains.h).

These upstream links track moving branches. Use the project's approved source and license policy. Record exact revisions and any permitted reuse before importing code or fixtures.

---

# All work orders

## First wave

### A01 · Boot the Rust kernel

**Needs** No predecessors

**Owns** `kernel/boot/`

Extend the existing kernel/boot probe. Export BootInfo with the v0 physical ranges, inspect ELF segments and publish the reserved challenge page and layout manifest. Check the fixed early console against the board contract. Record the exact Rust and QEMU package builds, versioned board and CPU. Reproduce the RAM, panic and unsupported-granule cases with make smoke.

**Acceptance** — Two RAM sizes reach a structured boot record. A forced panic is unambiguously different. Attach readelf output and device map. No normal boot claim until a guest really runs. Verify disjoint reserved spans and a usable frame range at both RAM sizes. The starter READY line alone does not complete this assignment.

### A02 · Establish the ARM64 ABI facts

**Needs** No predecessors

**Owns** `spec/arm64/`

Produce a versioned ABI fact sheet from approved public material for the three calls, user entry, stack, error flags, errno and unsupported calls. Split raw BSD, Mach traps, Mach messages and library calls. Record per-fact revision and confidence. Do not port implementation code.

**Acceptance** — Provide at least two success and two error vectors plus an independent decoding of a call site. Distinguish macOS observations, published source and our synthetic conventions. Explicitly identify unsettled facts.

### A03 · Freeze a real binary and a holdout

**Needs** No predecessors

**Owns** `research/targets/`

Find a redistributable, untouched thin ARM64 macOS CLI with a bounded deterministic operation. Inspect headers, fixups, imports, initializers and transitive dependencies with two readers. Try a vendor jq build as a stretch candidate. Choose a smaller public CLI if its dependencies dominate. Keep an independent holdout with the evaluator.

**Acceptance** — Manifest has release URL, digest, license evidence, architecture, minimum OS, dependency list, normal input and failing input. Privately give the evaluator the second project identity and hash. Commit only the sealed corpus identifier for that second project. No patched inputs or version-only success. Provide metadata and lawful acquisition recipe, no third-party binaries committed.

### A04 · Create independent Mach-O payloads

**Needs** No predecessors

**Owns** `fixtures/static/`

Use a small packer and assembled position-independent code, independent of the loader. Emit thin synthetic LC_UNIXTHREAD binaries for the success, fault and recovery sequence. Get the 16 challenge bytes through our v0 launch convention. Prove getpid twice, write, EBADF and exit 37.

**Acceptance** — Inspect commands and disassembly with an independent tool. Supply byte digests, a build recipe and known output vectors including a challenge with control characters. Guard fault is intentional and cannot print success. No SDK, libc or dynamic dependency.

### A05 · Parse and validate user images

**Needs** No predecessors

**Owns** `kernel/image/`

Review the existing no_std parser and check each v0 field. Publish independent machine-readable vectors and an adapter for A04 artifacts. Test boundaries and hostile inputs, including length arithmetic near integer limits. Preserve the narrow static profile and avoid allocation or mapping.

**Acceptance** — Host tests cover truncated and overflowing fields, wrong CPU, overlapping pages, W+X, entry outside executable range, file larger than memory, unknown required command and dynamic inputs. No panic on malformed tests. Publish plan vectors.

### A06 · Model user memory ownership

**Needs** No predecessors

**Owns** `kernel/memory/`

Implement bounded frame ownership, page layout, checked user-copy and mapping rollback using a host-backed physical memory adapter. Use configurable granule, start at 16 KiB. Expose address spaces and ordered invalidation actions to the hardware adapter.

**Acceptance** — Tests exercise reserved spans, wraparound, full-page boundaries, partial failures at each allocation, zero-fill, guard page, alias protection and zero leaked frames after destruction. Mocks live only in host tests.

### A07 · Specify and test exception entry

**Needs** No predecessors

**Owns** `kernel/traps/`

Create AArch64 trap frame, entry and return assembly with generated or asserted field offsets and a host-tested syndrome classifier. Use a local supervisor callback double, preserve general registers and SPSR and keep exception diagnostics distinct.

**Acceptance** — Compile objects for bare metal and inspect offsets. Host tests distinguish EL0 SVC, user abort and privileged panic. Provide a real EL0 probe and expected register sentinels for integration. Do not report hardware success until B03.

### A08 · Build a host verdict runner

**Needs** No predecessors

**Owns** `qa/runner/`

Preserve the existing boot-only runner and benchmark API. Add a separate T0 runner for G1. Implement a bounded runner that launches a specified process, sends fresh challenges via a reserved file and parses the v0 serial protocol. Mock the process locally with recorded and generated streams. Keep transcript, command, profile, seed and status.

**Acceptance** — Reject timeout, duplicate or missing terminal event, spoofed guest output, panic, wrong challenge, wrong status, truncated record, excessive output and stale logs. Separate boot failure, guest failure and harness failure. A replay reproduces each verdict.

### A09 · Capture reference observations

**Needs** No predecessors

**Owns** `qa/reference/`

Create a Mac-side runner for authorized tests with explicit argv, deterministic input and clean environment. Start with original small POSIX probes for calls and errors. Define a versioned machine-readable record, normalize process IDs by relationship only. Keep raw outputs separately. Audit the dependencies of a representative published kernel test. Report whether it can run outside Apple.

**Acceptance** — Host self-tests reject changed stderr, exit or data. Record real Mac version and architecture for native observations. If no Mac, deliver only a tested capture harness with pending native status, never invented Mac evidence. C01 owns native acceptance.

### A10 · Reproduce the competing baselines

**Needs** No predecessors

**Owns** `research/baselines/`

Independently attempt a pinned PureDarwin ARM64 minimal boot via its documented Nix target. Also assess a pinned Scion or Darling build on a supported host. Use isolated disposable test machines and an original CLI. Capture acquisition, boot, failure and runtime costs. Record Linux host ISA, target ISA and accelerator for each result. Separate emulator startup and compiler latency from guest runtime.

**Acceptance** — Separate each system, architecture and input. Attach actual commands, logs and hashes or document a specific reproducible blocker. A failed control can be accepted as a research finding. Never use a comparator as the macOS reference.

### A10-R · Prove the PureDarwin prompt with the fixed harness

**Needs** A10

**Owns** `research/baselines-rerun/`

Rerun the pinned PureDarwin ARM64 cold and warm boots from A10 with A10's fixed tsrun and a userspace-prompt marker that tolerates terminal escapes, fixed and committed before the run. Keep --fallback for Hydra substitution failures. Record host ISA, target ISA, accelerator (TCG) and separate emulator startup from guest boot time.

**Acceptance** — Two cold and two warm boots with actual commands, logs and hashes, classified by the A10 tool; the prompt phase is either observed in every run or a specific reproducible blocker is documented. Negative vectors show the marker does not match a partial or escape-broken prompt. Never use a comparator as the macOS reference.

### A11 · Define permitted inputs and boundaries

**Needs** No predecessors

**Owns** `policy/provenance/`

Inventory inputs, origin, revision, license, redistribution, service use, notices, object-only obligations, SDK access and unknowns. Propose separate original kernel, external open-source userspace and authorized reference lanes. Implement a metadata check for additions.

**Acceptance** — Include a small allowed and forbidden manifest and failing CI test for unknown provenance. Escalate unsettled policy to the responsible person. Do not treat your recommendation as legal clearance, distribute third-party assets or select an outbound license for the owner.

### A12 · Model dynamic linking early

**Needs** No predecessors

**Owns** `runtime/plan/`

Use original fixture bytes and independent Mach-O tooling to map LC_MAIN, LC_LOAD_DYLINKER, LC_LOAD_DYLIB, exports, imports, rebases, bindings and initialization for one controlled arm64 executable plus dylib. Produce a pure link plan and list of unsupported mechanisms.

**Acceptance** — Host tests include a nonzero slide, unresolved strong import, weak import, cycle, missing dylib and invalid fixup bounds. Output the first unsupported dependency. No host symbol fallback, no reliance on Apple caches.

## Kernel integration

### B01 · Connect the machine to memory management

**Needs** A01, A06

**Owns** `kernel/mmu/`

Implement EL1 tables with privileged device memory and separate EL0 address space from BootInfo and the memory model. Own cache synchronization, TLB invalidation and page permissions. Use a private link harness.

**Acceptance** — Demonstrate 16 KiB table walks under QEMU, user RX and RW/NX pages, an unmapped guard and cleanup after partial failure. Assert no alias is writable while executable. Preserve boot map evidence.

### B02 · Implement three Darwin calls

**Needs** A02, A06

**Owns** `kernel/bsd/`

Isolate trap decoding from syscall logic and provide getpid, write and exit using typed task state, checked user reads and separate stdout and stderr sinks. Write a standalone host test using the ABI fact sheet.

**Acceptance** — Prove stable positive PID, exact binary output, EBADF, EFAULT, zero bytes and no overflow. Verify carry and errno separately from C errno. Unknown requests produce a typed unsupported outcome, never silent success.

### B03 · Exercise EL0 without Mach-O

**Needs** B01, A07, A08

**Owns** `integration/el0/`

Use a disposable harness to attach vectors and MMU and enter a short raw instruction probe from EL1. Verify the actual exception return state, fault handling and privileged abort decision.

**Acceptance** — Real QEMU execution proves EL0 SVC, resume, register preservation, protected memory, NX and guard faults. Each user fault allows another launch. Unplanned kernel panic is fatal.

### B04 · Verify the image contract independently

**Needs** A04, A05

**Owns** `qa/images/`

Compare fixture and parser against a second inspector. Produce valid and invalid envelopes with complete expected segment maps. Test declaration versus mapping policy independently from implementation.

**Acceptance** — Check all expected rejection categories, including segment alignment, command size, overlap after rounding and truncated commands. A real dynamic executable is rejected by the static parser. Preserve minimized failures with deterministic seeds.

### B05 · Build the task launcher

**Needs** B01, B04

**Owns** `kernel/tasks/`

Translate a validated SegmentPlan into a new owned address space. Set PC, guarded stack, x0 and x1 for synthetic challenges. Protect final pages, roll back partial failures and provide deterministic close-on-exit for test handles.

**Acceptance** — Inject a failure after each segment and confirm no leaks. Check zeroed BSS, read-only text, executable PC, stack alignment and register initialization. Launch inputs do not trust privilege state from the file.

### B06 · Assemble the first kernel demonstration

**Needs** B02, B03, B05

**Owns** `integration/raw/`

Write the final link harness using real boot, memory, trap, image, syscall and task crates. Pass the reserved challenge to a valid, a faulting and a second valid task in one boot. Delegate root manifest updates to coordinator.

**Acceptance** — Run guest and runner together with binary challenges, different PIDs across distinct live tasks where applicable, terminal records and frame counts. Add unmapped buffer and unknown-call cases. No host-side execution of the payload.

### V01 · Show a Tirol boot screen under QEMU

**Needs** A01

**Owns** `kernel/bootscreen/`

Bring up a QEMU virt graphical display from the kernel (ramfb via fw_cfg, or virtio-gpu), with no firmware GUI. Draw an original Tirol wordmark or logo and mirror the boot console text onto it. Keep it a standalone crate and harness that uses the real kernel/boot; do not edit other owners' paths. Capture the screen with the QEMU monitor screendump and convert it to PNG. Original artwork only, nothing resembling Apple marks or look.

**Acceptance** — `kernel/bootscreen/check.sh --qemu` boots headless on the CI image, captures the display, and checks the framebuffer for the logo (pixel or hash probes) and the expected console lines. A negative control (display init skipped, or wrong stride) fails the check. The captured PNG is committed as evidence and stays under 200 KiB.

### G1 · Audit synthetic execution

**Needs** B06

**Owns** `qa/gates/raw/`

Independent evaluator rebuilds in two clean environments, inspects actual trap evidence, varies challenge values and corrupts a transcript. Check all negative tests from docs/kernel.md. Use the real test binary, no doubles.

**Acceptance** — Ten consecutive clean cold boots on one builder plus an independent clean replay on the other. Require guest exit 37 twice, one expected fault, full recovery, no leaks or unexpected panic and a negative control. Publish only a synthetic execution result.

## Dynamic runtime

### C01 · Freeze the native C probe

**Needs** A09, A11

**Owns** `fixtures/native/`

On an authorized Apple silicon Mac, compile an original tiny C CLI using a normal link, no custom startup. Use argv to vary write output, errors and return codes. Preserve the original file and exact build record in an approved artifact store. Do not commit SDK material.

**Acceptance** — Capture repeatable native results including empty, normal, long, Unicode and failure cases. Inspect CPU subtype, dependencies including compiler runtime symbols, and layout. A missing Mac or unclear transfer rights blocks acceptance, not the raw path.

### C02 · Plan runtime dependencies

**Needs** A03, A12, A11

**Owns** `spec/dynamic/`

Combine observed primary third-party metadata and the independent link model into a minimal profile with immutable evidence. Separate required and weak imports, image initialization, TLS, page size, signed metadata and any cache assumptions.

**Acceptance** — Every required item is assigned to a provider or marked unsupported. Return a ranked dependency graph with a minimal sample per missing class. No false success for unimplemented calls.

### C03 · Resolve a controlled dylib

**Needs** A12, A05

**Owns** `runtime/linker/`

Implement a guest user-mode Mach-O loader subset and independent synthetic executable and dylib with a callable symbol and observable initializer. Support only measured load commands and fixup forms. Use test address spaces now.

**Acceptance** — Two slides yield identical logical results, initialization occurs exactly once, missing strong symbol or library rejects, unsupported command fails explicitly, and fixups cannot escape mapped objects. Keep ELF and Mach-O semantics separate.

### C04 · Supply a small guest C library

**Needs** B02, A12

**Owns** `runtime/libsystem/`

Implement a guest-owned library with install-name resolution, arm64 exports, wrapper-level error conversion, basic per-thread errno storage, write, exit and getpid. Use own tests and public ABI facts.

**Acceptance** — Cross-check symbols and calling convention with independent inspection. Show raw failures become expected C results. No forwarding to a host library or fake success. Produce an inventory of all unresolved imports.

### C05 · Prepare user-mode startup

**Needs** B05, C03

**Owns** `runtime/start/`

Define a versioned internal loader handoff, argument and environment layout and bounded guest image store. Map interpreter and executable separately. Supply required runtime initialization before invoking main, retain EL0 throughout. Confirm FP/SIMD availability and preservation for ordinary compiled code before entry. If required, enable F03 or split a bounded single-task feature out first.

**Acceptance** — Prove argument termination, stack alignment, reserved register discipline, return-to-exit and read-only image lookup under two slides. Unrecognized interpreter path cannot resolve to a host path.

### C06 · Demonstrate controlled dynamic execution

**Needs** G1, C04, C05

**Owns** `integration/dynamic/`

Combine a controlled dynamic fixture and real guest dylib with the new kernel. Invoke an imported function using two slides, check initializer effect and remove its library for a negative run.

**Acceptance** — Guest executes real bound code at EL0, two inputs differ, missing dylib and malformed fixup are rejected cleanly, previous raw gate stays green. This result requires no Mac and cannot certify Mac parity.

### C07 · Close native probe gaps

**Needs** C06, C01, C02

**Owns** `integration/native/`

Run the frozen ordinary dynamic C executable and collect first observable divergence. Reconcile its true import and fixup closure with the profile. Ask the coordinator for small provider jobs when needed and retain the original bytes.

**Acceptance** — All C01 cases match with no missing dependency or unsupported call. Removing the guest library breaks startup as expected. Demonstrate input reaching main and exact guest output and status. Only adapt project-owned providers.

### G2 · Audit same-binary parity

**Needs** C07

**Owns** `qa/gates/native/`

Independent evaluator verifies identical guest and native input digests, controlled environment, outputs, errors, actual EL0 execution and previous gates. Add undisclosed test inputs and replay from scratch.

**Acceptance** — Capture native Mac version and second guest run. Require same byte hash, exact observable outcomes, no fallback, no new normalization after seeing failures. Report the specific binary and matrix, never platform-wide parity.

## Third-party applications and product decision

### D01 · Freeze third-party evaluation

**Needs** A03, A09, A11

**Owns** `qa/external/`

Run the exact approved upstream CLI and a second independent holdout on the reference Mac. Store expected results out of implementation branches. Allow only predeclared differences. Measure meaningful transformations and failures.

**Acceptance** — At least five valid and five invalid cases for the primary and a sealed second corpus. Record release provenance and show repeatability. Disclose dependency classes for engineering without disclosing held-out test vectors.

### D02 · Measure the same workloads on alternatives

**Needs** A10, D01

**Owns** `research/comparison/`

Use identical hashes and cases on PureDarwin and at least one compatible Linux runtime where supported. Compare results, failures, setup, boot, memory and per-job wall time. Keep architectures and accelerators distinct.

**Acceptance** — Record raw samples, exact versions, cold vs warm definitions, and any untried or unsupported combinations. Mark cost claims pending when equal-compute comparison is impossible. Identify a falsifiable benefit of the new kernel.

### D03 · Run the unchanged public CLI

**Needs** G2, D01

**Owns** `integration/external/`

Use original binary and identify the earliest unresolved dependency. Reduce it, assign a feature ticket, repeat on merges. Integrate input streams, real file effects and guest exit as applicable. No per-program dispatch.

**Acceptance** — All disclosed cases pass on unchanged bytes with zero unhandled dependencies. Errors match under the approved rules. Produce a trace of each resolved provider and a record of any rejected targets.

### G3 · Independently grade transfer to real tools

**Needs** D03

**Owns** `qa/gates/external/`

Run primary held-out cases and the independently chosen second project, compare against native results and retest previous gates. Fail if a dependency uses a fake success, external execution or hidden fixture-specific code.

**Acceptance** — Primary and holdout must both pass the predeclared matrix. Record separate results even on failure. A newly exposed defect becomes a regression and triggers a fresh, versioned holdout for the next claim.

### D04 · Decide what the kernel adds

**Needs** G3, D02

**Owns** `decisions/ci/`

Produce side-by-side evidence for the user requirement with ARM hardware and emulator results separated. Recommend whether to advance a CI pilot, keep a kernel research branch, or use an existing solution for this workload.

**Acceptance** — Compare correctness, operational overhead, per-successful-job time and host minutes. Give explicit unknowns, costs including retries and a stop case. Do not infer performance from a TCG run or from list prices alone.

## Features enabled by evidence

### F01 · Add local file and descriptor semantics

**Needs** B02, B05

**Owns** `kernel/vfs/`

Trigger on file probes. Implement a small in-memory filesystem, byte-accurate reads and writes, descriptors with shared offsets, stat layouts, seek, rename and path error behavior required by the workload. Start from host models.

**Acceptance** — Compare a frozen test directory including links, Unicode names, missing files, errno and offsets. Show no traversal into host paths. Explicitly report any unsupported case or normalization behavior.

### F02 · Expand VM and platform information

**Needs** B01, A02

**Owns** `kernel/vmapi/`

Trigger on observed mapping, timing, sysctl or commpage dependencies. Add measured VM operations and guest-native platform values. Use the chosen reference profile for layout facts.

**Acceptance** — Check mapping conflicts, shared vs private behavior as supported, protection transitions, time monotonicity and page-size reports. Unimplemented information requests remain explicit. No false hardware identity.

### F03 · Add scheduling and thread state

**Needs** B03, B05

**Owns** `kernel/threads/`

Trigger on pthread or process concurrency. Add preemption, wait/wake, TLS bookkeeping, FP/SIMD state and task exit discipline on one vCPU. Implement a deterministic host schedule explorer first.

**Acceptance** — Reproduce two-thread handoffs, wake-before-wait, cancellation and teardown. Context switching preserves integer, FP and TLS state under timer pressure. Check ownership after failure.

### F04 · Implement Mach ports and IPC

**Needs** A02, B05

**Owns** `kernel/mach/`

Trigger on a measured Mach dependency. Model per-task names, send, receive, send-once rights, message transfer, invalid names, queues and cleanup. Add only the required traps and message types.

**Acceptance** — Use state-machine tests for rights conservation, no access across unrelated tasks, full queue, timeout, destroyed port and failed transfer rollback. Demonstrate a two-endpoint guest round trip with actual transfer semantics.

### F05 · Expose Mach RPC and services

**Needs** F04, C04

**Owns** `runtime/mig/`

Trigger on a specific task, VM or bootstrap lookup. Pin approved interface facts and implement an independent bounded codec and service handler. Validate rights before acting. Add one service per child ticket.

**Acceptance** — Round-trip a successful message in the guest, reject invalid payloads and rights, handle missing services explicitly, prove no leaked rights after teardown.

### F06 · Implement process lifecycle

**Needs** F01, F03, C06

**Owns** `kernel/process/`

Implement the observed spawn and exec subset with argv, environment, descriptor actions, pipes, wait and signal behavior needed by the selected tool. Add fork only if demonstrated necessary.

**Acceptance** — Exercise parent, successful and failing child, repeated reaping, closed ends and termination while waiting. Verify no handle leakage or zombies and compare observable statuses.

### F07 · Implement event queues and asynchronous I/O

**Needs** F01, F03

**Owns** `kernel/events/`

Trigger on actual poll or kqueue use. Add only needed timers, notifications and descriptor readiness. Handle cancellation, close and timeout races. Source Mach events from F04 only if a consumer needs them.

**Acceptance** — Use independent model traces and live two-task guest tests. Exercise descriptor reuse, wakeup ordering, bounded waits and no busy loop. Separate public behavior from internal workqueue conventions.

### F08 · Extend runtime for a language toolchain

**Needs** C06

**Owns** `runtime/languages/`

Create one child per observed Go, Rust, Objective-C or Swift runtime requirement. Pin binary metadata, implement TLS and language-specific initialization only as evidenced and route missing kernel services back to their owners.

**Acceptance** — Run an unchanged real CLI and one independent error case for the chosen language on Mac and guest. Document exact unsupported surfaces. No language-wide claim.

### F09 · Provide VM storage and job I/O

**Needs** B01, F01

**Owns** `drivers/virtio/`

Add one bounded virtio block transport and a guest work volume, then a host-mediated input/output protocol. Keep writable scratch separate per job. Avoid host filesystem mounts or credentials.

**Acceptance** — Recover cleanly from reset, short I/O and disk-full cases. Demonstrate reproducible staged input, immutable base, independent scratch and teardown with no stale job output.

### F10 · Implement isolated networking when required

**Needs** B01, F03

**Owns** `drivers/network/`

If a frozen workload truly requires networking, implement loopback sockets first, then approved isolated virtual NIC and DNS fixtures. Keep network disabled by default.

**Acceptance** — Test socket errors, half-close, timeout, DNS failure and denied external destinations against local fixtures. Demonstrate a successful local request, no external dependencies and no host service exposure.

## CI pilot

### P01 · Define an offline CI job

**Needs** A03, A09, A11

**Owns** `pilot/workload/`

Freeze a real small permissively licensed project, build and test recipe, known failing commit and host-free dependency closure. Pick a toolchain with lawfully usable inputs. Establish Mac reference results and build artifacts.

**Acceptance** — Reproduce a clean success and a deliberate test or compile failure twice on a Mac. Freeze command, source hash, artifact semantics, allowed metadata variation and time limits. A missing usable toolchain is a blocker.

### P02 · Orchestrate disposable guest jobs

**Needs** F09, C06

**Owns** `pilot/executor/`

Build a local job API for staging a workspace, starting a fresh guest, running argv, extracting logs and approved artifacts, enforcing limits, cancellation and teardown. Begin with a trusted fixture.

**Acceptance** — A crashed guest, failed job, full disk, oversized output and timeout cannot be classified as success. Verify next job starts clean and no network, secret, writable host mount or shared scratch is inherited.

### P03 · Run and grade an entire build

**Needs** G3, P01, P02, F06

**Owns** `pilot/benchmark/`

Execute the offline build-test recipe with real tools in the guest. Compare observable output and artifact usability with the Mac. Prioritize missing runtime features by number of blocked steps. Repeat with cold and warm cache conditions.

**Acceptance** — At least one complete good build and one intentional failure on both platforms. Re-run the successful artifact on the authorized target where appropriate. No host build shortcuts or unacknowledged skips.

### P04 · Test acceleration and isolation

**Needs** G3, P02

**Owns** `pilot/platform/`

Move to a compatible AArch64 KVM host. Re-probe CPU features, granule and guest state. Measure baseline versus TCG and evaluate snapshot restore only after cold starts are reliable. Review VM boundary, untrusted image ingestion, host permissions, disk and entropy. Keep x86-64 TCG tests as a regression lane. Run the same artifacts on ARM64 and distinguish guest boot latency from host build time.

**Acceptance** — Provide separate profiles, cross-job isolation and restore-freshness tests, timeout recovery, repeatable cold and warm samples and a documented security review. Simulation never satisfies hardware results.

### G4 · Review readiness for a limited pilot

**Needs** D04, P03, P04

**Owns** `qa/gates/pilot/`

Independent review of the scoped, trusted offline CI project. Require a green and a deliberately red job, reference parity, separate host and guest accounting and a named owner for every unresolved risk. Confirm provenance review.

**Acceptance** — Repeat each good and bad case at least 30 times on the agreed hardware, report all failures and nearest-rank p50/p95, direct spend per correct job and comparison assumptions. No false passes. Record a decision limited to that workload. A separate review remains necessary for public multi-tenancy.

## Desktop and hardware

### H01 · Select a real machine and design a boot path

**Needs** A01, A11

**Owns** `hardware/board/`

Choose one buyable or available ARM64 laptop whose firmware and component documentation can be obtained. Verify owner-authorized removable-media boot, recovery and debug output. Map firmware, ACPI or DT, interrupt controller, storage and input.

**Acceptance** — Demonstrate a non-destructive removable boot and early console on the named revision. No internal disk writes. Report vendor firmware and redistribution limits. Stop if recovery or hardware access is unavailable.

### H02 · Make a reference laptop usable

**Needs** H01, G2, F06

**Owns** `hardware/bringup/`

Split PCIe, storage, display, input, power, thermal and Wi-Fi into separate driver tasks after hardware inventory. Start with a read-only boot and safe console, then port validated user programs. Require controlled shutdown before long tests.

**Acceptance** — Reboot into a guest shell, run the frozen synthetic suite and demonstrate basic keyboard, display and storage. Document power, thermal, suspend, battery and firmware gaps. A console alone is not daily-driver support.

### H03 · Handle application bundles and disk images

**Needs** C06, F01

**Owns** `desktop/packages/`

Implement a read-only subset for one permitted unencrypted DMG format and filesystem, plist validation, bundle lookup and CPU selection. Use an independently packaged original application first.

**Acceptance** — Reject unsupported formats, parent path escapes, inconsistent sizes, malformed property lists and unsuitable slices. Launch the unchanged payload through the normal loader. Mounting a DMG alone cannot count as an app pass.

### H04 · Implement one GUI path

**Needs** G2

**Owns** `desktop/frameworks/`

Select one independently distributed, rights-cleared native app and inventory its actual imports. Split Objective-C dispatch, Foundation, AppKit, text and compositor into child tickets. Start in a VM with software graphics and an original shell.

**Acceptance** — Run an unchanged application through launch, keyboard input, save, reopen and quit. Compare semantic results with a Mac. Gate Metal, SwiftUI and hardware acceleration separately on observed dependencies.

### G5 · Evaluate an installable desktop preview

**Needs** H02, H03, H04, F09

**Owns** `qa/gates/desktop/`

Combine verified boot path, app packaging, simple UI and OS update rollback on matched spare hardware. Use only removable or explicitly approved blank test media. Keep distribution and branding independent.

**Acceptance** — Demonstrate a fresh install on approved media, recovery, update rollback, file persistence and one unchanged app workflow. Report per-model driver gaps and per-app results. No App Store access, universal app promise or general daily-driver claim.

---

# Reference index and evidence policy

Checked for planning on 31 December 2026. These are starting references. Pin each exact revision, SDK and toolchain during discovery. Project reports have not been reproduced here.

## Platform and correctness

- [QEMU ARM virt](https://www.qemu.org/docs/master/system/arm/virt.html) documents machine versioning, device tree conventions and the need to select a 64-bit CPU. [Generic loader](https://www.qemu.org/docs/master/system/generic-loader.html) documents test data injection.
- [Rust bare-metal AArch64](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-none.html) explains the target and soft-float variant. [Apple arm64 calling conventions](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms) cover Apple-specific procedure calls. Validate syscall entry independently.
- [XNU BSD system calls](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/syscalls.master), [Mach traps](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/kern/syscall_sw.c), [Mach VM messages](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/mach_vm.defs) and [dyld](https://github.com/apple-oss-distributions/dyld) expose different boundaries. The table does not specify the entire application ABI.
- [Go 1.12 release notes](https://go.dev/doc/go1.12#darwin) describe moving Darwin system calls through libSystem. [One XNU test](https://github.com/apple-oss-distributions/xnu/blob/main/tests/vfs/open_symlink.c) references macosx.internal and DarwinTest. Avoid assuming that published tests build externally.

## Baselines and workload candidates

- [PureDarwin ARM64 VM](https://puredarwin.org/handbook/targets/arm64-virt.html) and [release caveats](https://puredarwin.org/handbook/release-notes/2026.12.html) describe an open Darwin stack and a QEMU serial shell. Validate the pinned revision, console, acceleration and actual applications.
- [Scion](https://github.com/inigo99/scion) advertises Mac CLI smoke tests. [Darling](https://github.com/darlinghq/darling) is another runtime comparator. Verify availability and exact supported architecture before ranking.
- [jq upstream downloads](https://jqlang.org/download/) offer a possible third-party target for transformations. No specific release or dependency closure has been accepted. Prefer a smaller candidate for the first trial where justified.

## Original implementation and third-party material

- [APSL 2.0](https://opensource.org/license/APSL-2.0) sections 1.4, 2.2 and 2.3 matter for externally deployed covered modifications, including some network-service use. Check source headers and individual dependencies as well. Separate interface facts, independent original code, and licensed reused code. Translating code into Rust is not evidence of independence.
- [Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf) and [Apple Media Services terms](https://www.apple.com/legal/internet-services/itunes/us/terms.html) impose distinct conditions on tools and App Store applications. Public documentation alone does not grant redistribution rights. Keep Apple development tools on authorized hosts. Review licenses for the exact artifacts and deployment with counsel before external use.
- Source tracking is an engineering control, not a legal opinion. A11 records authorship, origin, permitted use and approval status before external content enters the repository. Review any formal clean-room policy with counsel before exposing implementation workers to restricted source. If imposing that separation, curate the source list and branch visibility before running agents.
