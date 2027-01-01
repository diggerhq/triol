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
