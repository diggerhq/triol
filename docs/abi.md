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
