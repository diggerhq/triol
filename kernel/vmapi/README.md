# tirol-vmapi (F02)

Darwin-facing VM calls and platform information for Tirol. `no_std`, `forbid(unsafe_code)`, no
allocation. Built on A06 (`kernel/memory`) and B01 (`kernel/mmu`): this crate decides what a
Darwin call means, A06 decides which frames move, and every call goes through B01's `Mmu`, so the
stage-1 tables, TLB maintenance and kernel aliases change with the model.

```sh
kernel/vmapi/check.sh          # fmt, clippy -D warnings, host tests, mutants, aarch64 build
kernel/vmapi/check.sh --qemu   # plus the guest probe under QEMU virt-8.2
```

Every call returns a value, the Darwin errno the reference source gives for that input
(`Fail::Errno`), or `Fail::Unsupported { what, errno }`, which the kernel must surface as
`T0 UNSUPPORTED <launch> <what>`. Every tag matches `[0-9a-z_]{1,32}` (tested).

## Triggers

Observed in C02/C04: `svc.anon_memory` (malloc arenas need `mmap`/`munmap`), `svc.clock`
(`time`, `gettimeofday`), `page.size` (16 KiB). No commpage dependency was observed: the guest
libSystem is project-owned.

## VM calls (`vm.rs`)

Only private anonymous zero-fill memory is implemented.

| Request | Result |
|---|---|
| unknown `MAP_*`, `MAP_TRANSLATED_ALLOW_EXECUTE`, `MAP_UNIX03` without `PRIVATE`/`SHARED` | `EINVAL` (as reference) |
| file mapping, `MAP_SHARED`, `MAP_JIT`, `MAP_32BIT`, `MAP_TPRO`, `MAP_RESILIENT_*`, other flags | unsupported `vm_map_*` |
| anonymous VM flags in `fd` beyond the alias tag | unsupported `vm_anon_flags` |
| length 0 | unsupported `vm_map_zero_len` (reference returns early; result not pinned) |
| W+X | unsupported `vm_prot_wx` |
| `MAP_FIXED` unaligned / outside `[pagezero_end, user_max)` or on the commpage | `EINVAL` / `ENOMEM` |
| `MAP_FIXED` over anonymous pages | replaced with fresh zero fill; capacity checked first so a failure keeps the old pages |
| `MAP_FIXED` over image, stack or guard pages | unsupported `vm_fixed_overlap` |
| no hint / hint | first fit from `mmap_base` / rounded-up hint, skipping the commpage, one retry from the window bottom |
| `munmap` | holes allowed; unaligned, zero, overflowing or above `user_max` is `EINVAL`; loader pages unsupported `vm_unmap_fixed` |
| `mprotect` | length 0 succeeds; W or X implies R; hole `ENOMEM`; above a loader page's max `EACCES`; guard unsupported |
| anonymous R/RW ⇄ RX flip | unsupported `vm_protect_wx`: Darwin gives anonymous memory `VM_PROT_ALL` max, A06 refuses a W+X max |

`Stats` counts calls, outcomes, and pages mapped/unmapped/protected. A `Vm` owns one ASID and L1 root from B01's
`Machine`; `destroy` returns its frames, tables and ASID.

## Layout (`layout.rs`)

Reference profile `MACOS_ARM64_16K`: 16 KiB pages, hard page zero to `0x1_0000_0000` (A02),
user top `0x7FFF_FE00_0000` (xnu `MACH_VM_MAX_ADDRESS_RAW`, macOS), commpage
`0xF_FFFF_C000` for one page (xnu `_COMM_PAGE64_BASE_ADDRESS`), stack top `0x1_6FE0_0000` (A02).
`mmap_base` `0x3_0000_0000` is a Tirol choice. The commpage span is reserved and never mapped, so
an access faults visibly; there is no fake commpage.

## Clock (`clock.rs`)

`mach_absolute_time` is the guest counter, checked monotonic (a backwards value is reported as
`clock_not_monotonic`, never clamped). The timebase is reduced from the measured frequency
(62.5 MHz → 16/1). `gettimeofday(tp, tzp, mach_time)` writes each non-null pointer, zero
timezone, `tv_sec` narrowed through 32 bits like the reference; without an RTC anchor wall time is
unsupported `clock_wall`.

## Platform and sysctl (`platform.rs`, `sysctl.rs`)

`Platform` comes from `ID_AA64MMFR0_EL1.TGran16`, `CTR_EL0.DminLine`, `CNTFRQ_EL0` and the
device tree's CPUs and memory. `sysctl`/`sysctlbyname` answer `hw.machine` (`arm64`), `hw.ncpu`,
`hw.activecpu`, `hw.{physical,logical}cpu[_max]`, `hw.byteorder`, `hw.pagesize`,
`hw.cachelinesize`, `hw.tbfrequency` (quad by name, int by MIB), `hw.memsize`, `hw.cputype`,
`hw.cpusubtype` (`CPU_SUBTYPE_ARM64_ALL`). Identity names (`hw.model`, `hw.cpufamily`,
`hw.target`, `hw.product`, `machdep.cpu.brand_string`, `kern.ostype`, `kern.osrelease`,
`kern.version`, `kern.hostname`), `hw.physmem`, and every name not in the table are unsupported
with errno `ENOENT`. Size rules follow the reference: size query, `ENOMEM` without copy on a short
buffer (oldlen unchanged), a quad read into exactly 4 bytes narrowed or `ERANGE`, `EPERM` after
copying when a new value is given.

## Evidence

- `tests/`: 22 host tests on B01's real `Machine` over a sparse RAM, with a recording `Arch` for
  TLB, barrier and icache events; tables are checked by B01's walker and alias checker.
- `mutants.py`: 26 planted bugs, each must fail a test.
- `qemu/`: guest probe on QEMU virt (EL1). The VM calls build real B01 tables in guest RAM and issue real
  TLBI, barrier and cache instructions, but the MMU stays off (turning it on needs A01's high-half
  layout), so the tables are read back by B01's software walker, not the hardware walker. Four transcripts must match `qemu/expect/`: default, `-smp 2` (CPU count changes the answers), `virt-10.0` (1 GHz counter: timebase 1/1), and `-cpu cortex-a53` (no 16 KiB granule: refused). `F02Q MEASURED` lines (timings, wall seconds) are logged, not compared. Logs of the run cited in the PR are in `evidence/`.
- `stubs/README.md`: no stubs remain.
