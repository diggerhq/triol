# tirol-commpage (K10)

The arm64 commpage, user time and entropy for Tirol: the two pages libSystem reads, the `mach_absolute_time` / `mach_continuous_time` read protocol, `getentropy`, and the `hw.optional.*` / `kern.*` sysctls that depend on them. The library is `no_std`, `forbid(unsafe_code)`, and host-tested. A standalone probe kernel (`qemu/`) runs it on the emulated CPU, and an independent Python probe grades the result.

```sh
kernel/commpage/check.sh          # fmt, clippy, 12 host tests, wrong-offset host negative, aarch64 build, probe self-test
kernel/commpage/check.sh --qemu   # plus 4 guest runs graded by probe.py
```

Needs Rust 1.90.0 with `aarch64-unknown-none-softfloat`, `clippy` and `rustfmt`, and `python3`. `--qemu` also needs `qemu-system-aarch64` (10 or later, `virt-8.2`). Builds go to `build/` (gitignored).

## Pages

| Page | User VA | Access | Contents |
|---|---|---|---|
| RW commpage | `0xF_FFFF_C000` | user R, never X | signature, version 3, capabilities, CPU counts, memsize, cache line, time base |
| RO commpage | `0xF_FFFF_4000` | user R, never X | page shifts (14) |

Both sit in the 1 GiB nesting region at `0xF_C000_0000`. `map::map` installs them through B01's table editor in one level-3 table. It rolls back if the second install fails, and `map::in_nest` lets the VM layer refuse user mappings there. The kernel keeps its RW linear alias; B01's W^X checker accepts the pair (host test).

Field offsets live in `src/layout.rs` and, written separately, in `vectors/layout.json`. Only values are recorded; see `PROVENANCE.json`.

Values come from the CPU, not from a Mac:
- The capability word is decoded from ID_AA64ISAR0/ISAR1/PFR0/MMFR2.
- The cache line comes from CTR_EL0.
- The granule comes from MMFR0; without 16 KiB support `page::build` refuses.
- CPU count and RAM come from the device tree.
- Boot time comes from the PL031 RTC.

## Choices

- **Absolute time.** `TIMEBASE_OFFSET` is 0, so absolute time is the raw CNTVCT. `USER_TIMEBASE` is SPEC (`isb` + CNTVCT + offset, with the reader re-reading the offset until it is stable).
- **Continuous time.** `CONT_HWCLOCK` is 0 and `CONT_TIMEBASE` is 0: Tirol does not sleep yet. `page::set_*` update both fields at run time.
- **Not provided, stated rather than faked:**
  - APPROX_TIME (`APPROX_TIME_SUPPORTED` is 0);
  - `NEWTIMEOFDAY` (zero, so gettimeofday takes the syscall);
  - CPUFAMILY (0, no Apple identity);
  - the PAuth, fast-TLS, SME and AFP capability bits.
- **No user timebase.** When `USER_TIMEBASE` is NONE, `mach_absolute_time` returns `Unsupported("mach_absolute_time_trap")`; the trap itself belongs to the syscall layer.
- **Entropy.** `getentropy` over 256 bytes is `EINVAL` and a copy fault is `EFAULT`.
  - The source is RNDR (FEAT_RNG).
  - With no source it is `Unsupported("entropy_source")`, never predictable bytes.
  - A source that keeps failing is `EIO`.
- **Sysctls.**
  - K10 answers `hw.optional.arm.FEAT_*`, the legacy `hw.optional.*` names, `hw.optional.arm64`, `hw.cpu64bit_capable`, `kern.usrstack64` (Q) and `kern.boottime` (S, timeval).
  - Everything else goes to F02's table through `sysctl::Base`.
  - `hw.optional.arm.caps` (a different bit layout), `kern.osversion` and `kern.osproductversion` are refused with `ENOENT` as unsupported.
- **Unsupported paths.** Every unsupported path is a `Fail::Unsupported { what, .. }`. The guest prints it as `T0 UNSUPPORTED k10 <what>`, and the probe requires the set of those lines to match the refusals in the transcript exactly.

## Evidence (`evidence/`, QEMU 11.1.2 locally; CI runs QEMU 10)

| Run | Result |
|---|---|
| `-cpu max` | pass, 124 checks: 10^6 `mach_absolute_time` reads through the walked commpage, 0 backwards; the injected backwards step caught; RNDR entropy; every E04-stand-in sysctl Mac-typed |
| `-cpu cortex-a76 -smp 2` | pass, 122 checks: no FEAT_RNG, so entropy is refused as T0 UNSUPPORTED; NCPUS 2, UP clear |
| `-cpu cortex-a53` | refused (no 16 KiB granule), nothing mapped |
| `wrong-offset` build | rejected: `GRADE fail rw_active_cpus off=0x34 got=0x0 want=0x1` |

The guest reads the pages only through the PA that B01's software walker returns for each user VA, so a wrong mapping shows as wrong bytes. `probe.py` derives every expected value from the guest's `K10Q RAW` line and `vectors/layout.json`. Besides comparing each reference field, it requires every byte outside them to be zero, so a field at a wrong offset fails twice over. `test_probe.py` checks that 30 single mutations of a real transcript each fail the intended check.

Limits: the guest runs at EL1 with the MMU off (as F02's probe does), so no EL0 load executes; the hardware walk is B01's to prove.

## Sysctl list source

E04 (the ranked sysctl list) is not on main yet. The C02 jq profile (`spec/dynamic/profile/jq-1.8.2-macos-arm64.json`) names no sysctls; it imports only `arc4random`, which sits on `getentropy`. So the names answered here are the ones libSystem's commpage readers and `hw.optional` checks use. Re-rank against E04 when it lands.

## Stubs

See `stubs/README.md`: the loader's stack top. The base sysctl table is F02's `tirol_vmapi::sysctl::by_name`.

E04's ranking is not on main, so the sysctl list is F02's `kernel/vmapi` list (24 `hw.*`/`kern.*` names, answered by F02 and reached through `sysctl::Base`) plus K10's own commpage-derived names (`hw.optional.*`, `kern.usrstack64`, `kern.boottime`). The names do not overlap.

## Integration notes

- F02's `sysctlbyname` should ask `tirol_commpage::sysctl::own` first. F02's `Value` needs a struct (timeval) variant for `kern.boottime`.
- F02's layout reserves `0xF_FFFF_C000` as "never mapped". With K10 both commpage VAs are mapped user read-only, and `map::in_nest` is the check the VM layer should use for the reserved range.

## K10-1-2 · deterministic guest entropy

Run `kernel/commpage/test-seed/check.sh` with the Components toolchain (include
clang and LLVM 19's bin directory on PATH). Requires K10-1 in runtime/arc4random.
Before #344 lands, run in a temporary tree from the repository root:

```sh
tree=$(mktemp -d)
git archive HEAD | tar -xC "$tree"
git fetch origin pull/344/head
git archive 9868d834177b50c7dfcae8f12d1d0f9801945850 runtime/arc4random | tar -xC "$tree"
"$tree/kernel/commpage/test-seed/check.sh"
```

The opt-in `test-seed` feature exposes `entropy::TestSeed::default()` only in
debug builds. Cargo rejects release profiles even with debug assertions enabled.
Give each test launch its own cursor and reuse it for all getentropy calls.
The first six words encode RFC 8439 §2.3.2. Later words match the reseed stream
in K10-1's independent model. Short reads discard unused bytes of the last word,
as with RNDR. Stack guards always use hardware.

C06 on this base has no BSD 500 dispatch. The check runs K10-1's unchanged
guest driver with its temporary syscall adapter and _getentropy assembly stub.
The adapter in this directory removes the embedded test generator and wires
the C06 task to K10. It checks both slides through reseeding, default ELF
symbols, and rejection of a seeded ELF and a one-word shift. No production
syscall route or shared manifest changes here.
