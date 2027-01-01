# Tirol | A parallel plan for a Darwin-compatible kernel

**The first defensible product claim is that a named set of unchanged ARM64 macOS command-line programs produces the same results on a new, independently booted Rust kernel as on a reference Mac.** Begin with a narrow kernel experiment. Make application compatibility a separately measured result. Track the cloud use case separately from desktop hardware.

Tirol is a working name. The starter boots a freestanding ARM64 kernel under QEMU on Linux and contains a separate synthetic Mach-O parser. Run `make verify` from the repository root. The MMU, user tasks and Darwin runtime remain future work. The first gate is open. A01, A05 and A08 have partial implementations, all 12 initial assignments remain available, and no ticket has been auto-accepted. Refer to [the task registry](planning/tasks.json) for dependencies and exclusive paths, [shared contracts](docs/contracts.md) for interfaces, and [the coordinator brief](COORDINATOR.md) for operating rules. The first 12 prompts are also ready to copy in `first-wave/`.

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

**Do not allocate one agent per syscall up front.** Correctness often depends on a shared descriptor table, VM lifetime, Mach right, thread or scheduler. Assign one owner per invariant and several independent test producers. Where an interface is still unsettled, keep the implementation and its first consumer close together. See [the risk register](docs/risks.md) and [technical notes](docs/abi.md).

## Engineering decisions and exclusions

- The shortest path to evidence is one guest CPU under QEMU TCG, a freestanding Rust kernel, a small guest-owned runtime and one fixed macOS/arm64 reference profile. Treat 16 KiB pages as a tested target and machine-specific constraints as hypotheses. The bare kernel boots as ELF. Its user processes are Mach-O.
- PureDarwin supplies a baseline experiment. Its firmware, kernel collection, device tree, userspace, libraries and init services may be tightly coupled. A replacement kernel cannot be assumed to boot that root image. Evaluate grafting an open userspace component only after measuring its interfaces and reviewing rights.
- The first user-visible workload is executing an existing Mac CLI. A native SwiftUI application, an iOS environment, Apple services, Xcode, App Store integration and third-party Mac app licenses each have further constraints. Do not put them on a kernel completion checklist.
- There is no assumed completion date. Review the first traces and import inventories before estimating. After the first two integrations, use observed task duration, queue wait and failure rates by work type to estimate the longest remaining dependency path. Give research items an experiment budget and a decision, never an invented fixed delivery date.
