# fixtures/static — A04 synthetic Mach-O payloads

Two original, SDK-free, thin arm64 `MH_EXECUTE` payloads for the v0 raw-entry proof, built from
assembly by a small standalone packer. Nothing here reads or links `kernel/image`.

| Fixture | Launches | Behaviour under a correct v0 kernel |
|---|---|---|
| `success` | 1 and 3 (recovery) | getpid twice (positive, equal), `write(1, x0, 16)` returns 16, `write(1000, x0, 16)` fails with carry set and errno 9 (EBADF), exit 37 |
| `guard_fault` | 2 | loads from `align_up(sp, 16 KiB) - 32 KiB`, the first byte of the guard page below the single stack page, and must fault. It has no `write` call at all; if the load survives it exits 80 |

Each check in `success` that fails exits with its own status (64–72, listed in `vectors.json`), so
37 means every check passed. Before every call the carry flag is forced to the wrong value, so a
kernel that does not set or clear carry explicitly cannot get 37. After `exit` comes `udf #0`: an
exit that returns faults instead of running on.

## Layout

```
0x000  mach_header_64   arm64 / subtype ALL / MH_EXECUTE / ncmds 2 / MH_NOUNDEFS
0x020  LC_SEGMENT_64    __TEXT  VA 0x100000000  vmsize 0x4000  fileoff 0  filesize = file  r-x/r-x  no sections
0x068  LC_UNIXTHREAD    ARM_THREAD_STATE64, 68 words, all zero except pc = 0x100000190
0x190  code             position independent: no data, literal pools, absolute addresses or relocations
```

The kernel owns sp, cpsr and all other registers. v0 launch convention: x0 points at the read-only
16-byte challenge, x1 = 16. v0 calls: `svc #0x80`, selector x16 (exit 1, write 4, getpid 20),
result x0, carry set plus positive errno on failure.

## Build and check

Needs GNU binutils for aarch64 (2.46 used), LLVM (19.1.7 used: llvm-mc, llvm-objcopy, llvm-objdump,
llvm-readobj, llvm-otool) and, for the tests, python3 with `unicorn==2.1.1` (`requirements-test.txt`).

```sh
cd fixtures/static
./build.sh                  # GNU as; writes build/{success,guard_fault}.macho (git-ignored) and prints sha256
ASM=llvm OUT=/tmp/l ./build.sh   # same bytes from llvm-mc
./check.sh                  # build, independent inspection, 15 unit tests (A04_REQUIRE_EMU=1)
python3 -m tests.inspect_tool build/success.macho    # load commands + disassembly report
```

Expected digests (also in `vectors.json`):

```
277a8e31da4b8ef58d18f3fde42df5e7585cb87da2f616dbdb67d9b71876fdc2  success.macho      (628 bytes)
55411797b27072359fe3553297653c2b6ae33299351149b9b4fc19849182619a  guard_fault.macho  (440 bytes)
```

## What the tests prove

- **Build** — both assemblers produce identical bytes matching the recorded digests; rebuilds are
  identical; the object has no relocations (checked with llvm-readobj).
- **Independent inspection** (`tests/inspect_tool.py`) — load commands from `llvm-objdump --macho`,
  instructions from GNU objdump on the raw file. Enforces the profile: header fields, exactly one
  segment and one thread command, r-x only, only pc set, pc after the commands, only `svc #0x80`,
  no privileged or system-register instructions, branches stay in the code, and the set of call
  selectors (guard_fault: exit only). Negative cases: 13 byte mutations and 4 well-formed extra
  commands (LC_LOAD_DYLINKER, LC_LOAD_DYLIB, LC_MAIN, LC_UUID) are all rejected, with a control
  showing the extra-command variants are well formed.
- **Fake-kernel model** (`tests/fakekernel.py`, test configuration only, not gate evidence) — runs
  the real bytes in Unicorn with a model of the v0 convention. Success exits 37 for three
  challenges (ASCII, control bytes including `\n T0 END \r\n ESC DEL 0xff`, zeros) and pids 1, 42,
  2^31-1; the modelled serial transcript of launches 1–3 matches `expected_serial`. guard_fault
  faults at the ldr for three initial SPs inside the stack page. Six broken kernels (pid changes,
  pid 0, short write, bad fd accepted, wrong errno, carry ignored) and x1 = 15 each give their own
  non-37 status; a mapped guard page gives 80 and no write.

`evidence/` holds the logs of the run in the PR: tool versions, check output, otool reports and a
cross-check with the `kernel/image` parser at base 1b20479 (both files accepted with the expected
plan). That cross-check was run from a throwaway crate outside the repository.

## Limits

- Not yet run in a guest: that needs B05 (task launcher) and B02 (calls). A DATA record, the EL0
  trap and real termination are only modelled here.
- The call numbers, carry convention and EBADF = 9 come from the v0 contract (A02, provisional);
  they were not observed on a Mac in this ticket.
- Descriptor 1000 is the invalid descriptor; the kernel must not open it in a fresh task.
- The fault probe assumes a single 16 KiB stack page with SP inside it, as in v0.

## Provenance

All files here were written for Tirol in this ticket (by an AI agent, Claude, in an OpenComputer
thread) from public interface facts: the Mach-O header, segment and thread-command layouts and
ARM_THREAD_STATE64 (as in the Mach-O references cited in `kernel/image/README.md` and docs/abi.md)
and the Arm A64 instruction set. No code was copied; no SDK, libc or Apple binary is used. Build
products are not committed or distributed. No license is claimed.
