# Tirol boot probe

This independent, dependency-free Rust crate builds a freestanding ARM64 ELF. It exercises privileged entry and polled serial output on a single QEMU virt CPU. It has no filesystem, userspace, Apple binaries or Mach-O loader.

## Run the crate by itself

From this directory with the repository's Rust toolchain installed, run

```sh
cargo test --lib --locked
cargo build --locked --target aarch64-unknown-none-softfloat
qemu-system-aarch64 \
  -machine virt-8.2,gic-version=3,virtualization=off,secure=off \
  -cpu max -accel tcg -m 512M -smp 1 \
  -display none -monitor none -serial stdio -nic none -no-reboot \
  -kernel target/aarch64-unknown-none-softfloat/debug/tirol-boot
```

Use a QEMU package that lists the chosen board under `-machine help`. A healthy boot prints

```
TIROL BOOT
TIROL EL 1
TIROL RAM_MIB 512
TIROL GRANULE_KIB 16
TIROL READY
```

The guest parks in WFE. Stop a manual run with Ctrl+C or terminate QEMU from another terminal. For a negative control, rebuild with `--features force-panic` and rerun the same command. The final line should become `TIROL PANIC`. Rebuild without that flag to restore the default executable.

## Hardware contract

- For QEMU's bare-metal ELF path, the device tree begins at RAM base 0x40000000. The linker reserves 2 MiB below the first ELF load segment at 0x40200000. The stack is 128 KiB. The guest checks EL1, initializes BSS, installs fatal vectors and keeps interrupts masked.
- This profile assumes the primary PL011 at 0x09000000 for early diagnostics. An allocation-free parser checks the device tree for that UART and reads the size of the single memory bank. Only v17 flat trees with 64-bit root address and size fields are supported. No need for a host DTB file.
- The granule event means the CPU advertises stage-one 16 KiB support through ID_AA64MMFR0_EL1.TGran16. The MMU remains off. Translation, protection and user tasks require their own tests.

The host tests exercise truncated inputs, invalid offsets, broken sizes, console mismatch, two RAM capacities and the granule field. Later A01 work can expand this small BootInfo into the reserved-region handoff and replace the early fixed PL011 assumption with device discovery before serial output.

## References

- [QEMU ARM virt and bare-metal boot protocol](https://www.qemu.org/docs/master/system/arm/virt.html)
- [Flattened devicetree format](https://devicetree-specification.readthedocs.io/en/stable/flattened-format.html)
- [Arm memory model features register](https://support.arm.com/documentation/ddi0601/2026-06/AArch64-Registers/ID-AA64MMFR0-EL1--AArch64-Memory-Model-Feature-Register-0)
