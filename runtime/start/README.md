# runtime/start — C05 user-mode startup

Launches one Mach-O task at EL0 from a bounded guest image store: plans with A12
(`runtime/plan`), loads the executable and its dylibs with C03 (`runtime/linker`), maps the
interpreter separately, lays out the stack and hands control to the interpreter's startup,
which runs initializers, calls `main` and returns through `_exit`.

Run `./check.sh` (host tests, no_std build, QEMU EL0 run at two slide sets).

## Pieces

| Path | What |
|---|---|
| `src/store.rs` | Guest store v0: default ≤64 entries, ≤16 MiB, exact absolute paths (no `.`, `..`, `//`, NUL), kinds executable/dylib/interpreter; `blob()` serializes it for the guest (`TST0`). Interpreter entries are invisible to planner and loader. |
| `src/stack.rs` | Argument block v0 at the stack top: `argc, argv…, 0, envp…, 0, apple…, 0`, then strings; sp 16-aligned; ≤256 args, ≤256 env, ≤16 apple, ≤64 KiB strings. |
| `src/handoff.rs` | Handoff v0 (`TSH0`), one read-only page, address in x0 at entry. Field table in the module doc. |
| `src/interp.rs` | Interpreter policy: only `/usr/lib/dyld`, only from the store as kind interpreter; must be a self-contained dylib exporting `__tirol_start`. Any other path → `unknown_interpreter`; nothing is ever looked up on the host. |
| `src/launch.rs` | `launch()`: plan → resolve interpreter → C03 load → map interpreter → bind `_exit` → map store (R), guard + stack (RW), handoff (R). Returns the EL0 entry state. |
| `src/bin/tstart.rs` | Host CLI producing a RAM image + launch descriptor for the QEMU harness. |
| `guest/` | The interpreter (`/usr/lib/dyld`): `__tirol_start` checks handoff, argument block and read-only store lookups, runs initializers, calls `main`, exits with its result. No x18, no FP/SIMD. |
| `harness/` | Minimal EL1 test kernel for QEMU `virt`: 16 KiB granule, user pages per descriptor, serves `exit`/`write`/`write_nocancel`/`getpid`, reports faults. FP/SIMD through B08 (`kernel/fpsimd`: enable, initial state, save/restore around every trap). `enter_el0.S` installs an A07 `TrapFrame` and `eret`s. Test double for the kernel, not a stand-in for B05/B07/B08. |
| `b05/` | Test-only C05 → B05 adapter crate (needs `kernel/tasks`). |
| `fixtures/` | Test program, one dylib with a constructor, and a libSystem built from C04. |
| `tools/run.py` | Builds everything, runs guest and refusal cases, compares against `vectors/v0.json`. |

## Entry state (the contract with B05/B07)

`Launched.entry.frame()` returns this as an A07 `tirol_traps::TrapFrame` for the
kernel to install. At the first EL0 instruction: `pc` = interpreter `__tirol_start`, `sp` = argument block
(16-aligned), `x0` = handoff page, all other general registers 0 (x18 included, reserved
and never written by startup), `SPSR_EL1 = 0` (EL0t, DAIF clear). FP/SIMD must be enabled
for EL0 (`CPACR_EL1.FPEN = 0b11`, B08) before entry and V registers preserved across traps:
ordinary compiled code uses them (the fixture's `main` does), and with FPEN off the first
FP instruction traps (`ec=0x7`, covered by `neg_fp_disabled`). `main` returns into startup,
which calls libSystem `_exit(status)`.

## Launch through B05/B07, FP/SIMD through B08

B05's `launch` takes static A05 images only (C05's dynamic `c05prog` is refused there:
`MH_DYLDLINK`/`MH_PIE` → `Error::Header`), so C05's prepared space and frame start through
B07's `from_prepared` (`kernel/launch`), which reuses B05's handles, exit and teardown.
`kernel/launch/c05/` runs this package's program through B07 in QEMU at EL0 on both slide
sets (`kernel/launch/check.sh`). The harness uses B08's C API (`kernel/fpsimd`); a planted
corruption of the restored FP state fails 6 of the 25 `run.py` steps (`trap_changed_regs`),
so the fixture's `main` depends on it. No stubs remain.

`b05/` shows C05's layout feeding B05 today, within B05's v0 limits: after B05's real
`launch` of a static image, `seed()` writes C05's argument block into B05's stack page
and C05's handoff into its read-only challenge page, then sets the frame with
`Entry::frame()` (x1 = 16 becomes 0). Tests: layout read back through the task's own
translation, handoff read-only to EL0, B05 `exit` still releases everything; refusals
(block larger than one page, handoff larger than a page, C05 bounds) change neither
frame nor memory; A05 refuses MH_DYLDLINK/MH_PIE. `check.sh` runs it when
`kernel/tasks` exists and prints `NOT RUN` otherwise.

C05 passes the intact A12 plan to `tirol_linker::load_c05`. The loader
checks the recorded commands against each stored image. Both profiles validate
`LC_DYSYMTAB` ranges. Ordinary launches reject unverified signatures
before mapping. The host tests exercise both slides with the intact signed
fixture and a signature extending one byte past EOF, with both raw and
rounded link-edit layouts. Unsigned controls must have no signature ranges. The latter yields
`image_mismatch`. Only the K08-enforced entry may load a signed main.

## Known gaps worked around here (reported in the PR)

- The older fixtures retain their rounded `__LINKEDIT`. The TLV pair and protected provider use the original linker output.
- A12 rejects `__init_offsets`, empty classic bind streams and lld's lazy rebase+bind pair
  → fixtures use `-no_fixup_chains` and call imports through bound pointers.

## TLV registration (A12-1-2)

After C03 applies fixups, C05 visits dependencies in A12 ordinal postorder,
including images with no constructor. For each loaded image with a
`tlv_v0` descriptor array, it resolves `_tirol_tlv_register` in the image
that supplied `__tlv_bootstrap`. This requires the two exports to live
together. Only an aligned executable address qualifies.

TSH0 flag bit 1 enables a table at the byte offset stored in header word
120. It contains a little-endian u64 count followed by seven u64s per
image (provider PC, template VA, initial bytes, total bytes, log2 alignment,
descriptor VA, descriptor count). Without TLVs the offset and flag stay zero
and the existing page layout is unchanged.

At EL0 on the main thread, the interpreter validates the table bounds, then
calls L01 once per row **before the first initializer**. The same thread
runs the constructors and main. A missing registration export or negative
L01 result stops immediately via L01-1. The harness reports
`T0 UNSUPPORTED 1 tlv_unregistered_image`. A missing bootstrap bind itself
is still a planning error.

`check.sh` builds protected libSystem via `../libsystem/build-protected.sh`
and two synthetic TLV images. The host reads QEMU's filtered CPU trace in
`target/c05-run/tlv/initializer_reads_tlv/calls.log`. It checks the two
registration calls and both constructor PCs in order against llvm-nm, including
the six argument registers at each registration. In TCG both constructors read initialized
and zero-fill storage and increment the initialized values. Main checks both
images for those increments and zero-fill. Three controls hide the export,
move registration after constructors or remove it in temporary builds.

### Loaded image capacity

The default 64-entry store fits 63 program images plus dyld. The
interpreter has its own TSH0 header field and consumes one TST0 store
slot. Only signature-enforced aliases loads with a large store can
exceed the C03 limit of 80 program images. Both sides of the handoff
support 160 records. The one-page handoff, initializer, fixup, store byte,
translation table and frame limits still apply independently.

For the cross-stack regression use the expanded A12 planner (#491).
From runtime/start run `bash check.sh` then
`python3 -I tools/capacity.py target/c05-run`. The script links extra
dylibs from the original C05 build objects under distinct install names,
checks their mapped text regions and boots 39, 42 and 63 program images with
dyld at both slide sets. This exercises actual dependencies in addition
to the existing store-only 65th-entry refusal. No Darling files are used.

### Dependency profiles

Use `tstart --reexports` or `launch::launch_with_profile` for the A12
whole-dylib profile. Only dylibs may use LC_REEXPORT_DYLIB. C03 repeats
planning against the store before mapping, compares the complete plan,
then checks the resolved value against the final provider. Normal and
protected startup retain strict planning. Upward dependencies
and signed images remain unsupported in this profile.

`tools/reexports.py` runs from check.sh. It links the original C05 fixture
object as a provider behind a separate umbrella. Both slides must reject
the default launch and missing provider, then run the provider initializer
and exit through libSystem under QEMU with opt-in.

To exercise four return dependencies with signed ARM64 constructors, run
`python3 -I tools/ordered.py target/c05-run` after `cargo build --locked`
and `python3 -I tools/run.py`. This optional test uses ldid 2.1.5 with
explicit ad hoc signing. It sets the upward command on freshly linked
unsigned leaf fixtures before signing. For each slide, 15 profiles must
fail planning with a dependency cycle. With all four edges upward, each
leaf sets a different bit in its parent before the parent records its PID.
The guest must report a matching PID and exit 37. The test exercises the
ordering rule using original C05 fixtures. It does not load AppKit.

For larger inputs, `tstart --aliases --verify-signatures --large-store`
raises the aggregate store input limit from 16 to 128 MiB, including the
entry table, paths and padding allowance. It keeps signature enforcement
and allows 161 entries. The signed regression boots 72 and 80 images plus
dyld and rejects a 162nd entry before writing a launch. Lookup runs with
80, 107, 128 and 160 signed program images include Objective-C events from
index 3 through the final image. Both slides must reach exit 37 and
reject a duplicate of the final index (79, 106, 127 or 159) with exit 101.
Adding native Swift and Combine to the Ghostty preflight exceeded the
previous 80 MiB input limit. The ceiling matches the 128 MiB frame pool
so the planner can diagnose dependencies before mapping. A store near the
ceiling cannot launch in that pool. Its read-only copy must share guest RAM
with the mapped images, stack and startup state.

By default the C05 test launcher reserves 1,536 frames of 16 KiB (24 MiB) and one
additional virtual slot for the stack guard. Its standalone QEMU harness allows 144
translation tables and 1,536 mapped pages. A full descriptor occupies
36,992 bytes of the 64 KiB gap before the default RAM base. The table
budget depends on virtual spacing as well as page count. The 107- and
128-image fixtures place the extra libraries 64 MiB apart so each uses a
separate L3 table. The 160-image fixture uses 16 MiB spacing to share L3
tables. At 64 GiB spacing each library also needs its own L2 table.
The harness detects exhaustion and stops before entering EL0.

For verified standalone launches, `--large-store` also allows 8,192 frames
(128 MiB). If all mappings fit the default pool, the launcher emits the
original 24 MiB RAM image. Otherwise the QEMU driver loads the descriptor
at 0x47fc0000. At capacity its 196,736 bytes fit below RAM at 0x48000000.
The larger frame pool ends at 0x50000000. It overlaps the child replacement
area, so the single-child kernel rejects this layout before mapping.
Single-child and disk builds retain their 48 and 49 translation tables. A signed fixture fills the
larger pool with stack pages and tests rejection at 8,193 pages.

For standalone launches only, add `--extended-frames` to
`--aliases --verify-signatures --large-store` at the default RAM base.
This permits 9,216 frames (144 MiB) ending at 0x51000000. The last
16 MiB overlap the child catalog, so tools/run.py refuses that combination.
The single-child kernel continues to reject large descriptors. The
221,312-byte maximum descriptor still fits at 0x47fc0000. The input store
limit and 24 MiB fallback are unchanged.

The signed C05 fixture models an 8,647-page hosting workload with stack
pages and boots at the 9,216-page limit. The launcher and kernel each
reject 9,217 pages. These are frame capacity checks only. They do not
exercise SwiftUI or prove that a particular image layout fits the page tables.

The startup check runs capacity.py at 16 MiB library spacing. With 42
images plus dyld it grows the stack to model the 1,222 and 1,317 mapped
pages projected for echo and jq. These fixtures do not reproduce the exact
segment layouts or run those binaries. A separate sweep checks 1,536 pages
and rejection at 1,537 by both launcher and harness.

The separate `tstart --upward` mode selects `LinkProfile::Upward`. This
adds required upward loads on dylibs and uses the planner's bounded
initializer-free cycle policy. Revalidation covers initializer order,
ordinals and providers. The unsigned test provider uses an upward
libSystem import for getpid in its constructor. Re-export-only mode
must refuse it before mapping. Weak definition coalescing is still
unsupported. The protected paths remain strict.

The experimental `--weak` profile adds classic weak pointer coalescing for
dylibs. `--aliases` also enables direct export aliases, prefix terminals and
checked lazy pointer pairs. Select exactly one extended profile. As with
`--upward`, the loader recomputes the plan before mapping. These options
affect launch planning only. Direct symbol lookup still uses the strict
export reader. Protected launches remain strict.

The C05 generated provider reads weak data in its constructor. A second
fixture directs the executable's `_fix_state` import through an explicit
alias. Each requires the previous profile to refuse before launch and the
selected profile to report a matching PID and exit 37 at both slides.

### Signed aliases replay

Use `tstart --aliases --verify-signatures` to prepare a C05 harness image
with K08 preflight. The main executable must have a supported ad hoc
signature. Each signed dependency must independently pass the same checks.
Unsigned dependencies remain permitted. The loader compares staged code
for every planned image with its source before enabling execution. The
separate interpreter follows the existing C05 interpreter rules. Other
profiles and guest mutations cannot be combined with this verification flag.

The verified launch JSON reports main signing slots and compared text bytes.
Its `fixup_counts` array reports applied actions per image in load order,
excluding the interpreter. Sum the counts for the aggregate. The verified
aliases limit is 196,608 actions, or 303,104 with `--large-store`. A loader
refusal reports `too_many` with detail `fixups`. A planner refusal reports
`too_many_fixups` and the image. Only signed dylibs in the large profile
may exceed the default 65,536 per image. The 69,632 limit covers the
67,303 actions in signed AppKit. The L04 view and window --screen clients
plan 272,630 and 272,624 fixups respectively after decoding 280,222 and
280,216 raw actions. The signed generic Swift NSView subclass probe with L15 Core
plans 291,914 fixups across 105 images. A host-only plan for the signed generic
NSHostingView label client with Combine and concurrency needs 301,724 across
109 images. The aggregate limit rounds this up to a
multiple of 4,096.
`launch_verified_aliases` returns pending main task state to its caller.
After successful loading, tstart publishes the verified main in a temporary
K08 task slot and queries its status using the assigned PID and generation.
Descriptor word 15 holds the resulting 32-bit flags. Zero means unavailable.
With the initial thread enabled, the initial task leads its own process group.
The no-argument getpgrp (81) returns the launch PID, inherited by a child.
The default harness does not create children.

The initial-thread profile assigns one immutable guest account (UID 501,
GID 20). getuid/geteuid (24/25) and getgid/getegid (47/43) read the
same identity as task_info (3405, TASK_AUDIT_TOKEN 15). This profile
has no login session, credential changes or new filesystem permission
checks. Its eight words are the unset audit ID, effective UID/GID, real
UID/GID, active guest PID, default audit session ID and process version.
EL1 allocates a boot-local version at launch, fork and successful exec.
It preserves the version on process switches and refuses exhaustion
before changing the process. The token describes the current task only.
It provides neither an AX element reference nor a cross-task transport.

Run `bash runtime/start/check.sh` from the root. Signed startup modes g
and b check the launch PID (including 7301), children, parent restore,
short counts, a 79-byte receive buffer and exact and oversized counts.
The stream test checks exec and switches. The Unix timer test checks
kernel sender identity. The existing lookup test exercises flavor 17.
Interface facts from Darling XNU 45136fd1 (APSL 2.0), osfmk/mach/task_info.h
and message.h, osfmk/kern/task.c, bsd/bsm/audit.h and bsd/kern/
{kern_prot.c,kern_exec.c,syscalls.master}. Original implementation.

Set `C05_SINGLE_CHILD=1` when running `harness/build.sh` to enable child-first
scheduling on the initial-thread profile. On fork (2), EL1 saves
the parent's trap frame, FP/SIMD, TLS, alternate stack flag, writable
image pages, arena pages and permissions. The checkpoint reserves 56 MiB
for pages in the QEMU virt kernel. The child runs first at the same
virtual addresses, with a fresh Mach namespace and a new PID.
Each process has one thread. In this profile, thread_selfid (372) returns
a stable 64-bit ID with bit 32 set and the process ID in the low bits.
The parent retains its ID across forks. The child inherits descriptors referencing the same open file descriptions.
The child sees its parent through getppid (39). It can use setpgid (82)
to create its own group or return to the parent’s group. The parent is
the session leader. Wait selectors use the child's group at exit.
WUNTRACED and WCONTINUED allow collection of normal exit status. This
profile produces no stop or continue events. Normal exit (1) closes
child descriptors, resumes the waiting task and leaves an exit status
for wait4 (7 or 400). A failed status copy leaves that status available.
Up to eight completed children can await collection. Later stages can
join a group retained by an earlier stage. A nested fork or a full exit
queue returns EAGAIN. Children cannot reap siblings.

In this profile, pipe (42) returns read and write descriptors in x0 and
x1. F01 stages reads until the user copy succeeds. Writes up to 512 bytes
are atomic. An exec producer that fills a 4096-byte pipe yields to the
shell so it can start a reader. When the reader drains that same pipe,
EL1 resumes the producer. A blocking wait can also resume the producer,
for example after the shell closes the last read descriptor. WNOHANG
returns zero for a live producer. A write without readers returns EPIPE
without signal delivery. The signed probe checks 32 KiB of ordered data
with uneven read sizes, EOF, independent PIDs, groups and exit statuses,
nonblocking writes and a broken pipe at the first blocked write.

Only one producer and one reader can stream at a time. Nonblocking calls,
unsupported blocking patterns and waits that cannot make progress return
EAGAIN. A child fault still stops the guest. There is no rusage,
signal delivery or terminal job control.
The general scheduler and process subsystem are unchanged.

### Queued Mach delivery between guest processes

Single-child processes have distinct F04 task and service spaces in one
IPC pool. Fork and exec inherit only the explicitly installed bootstrap
send right. Self task_set_special_port (3410, selector 4, COPY_SEND) and
task_get_special_port (3409) hold and retrieve it. It starts unset.
Only the running task's local service handles change on a switch.
Teardown destroys both spaces and leaves other tasks' queues intact.

Mach trap -31 accepts zero-timeout send (0x11), receive (0x102) and
receive with an audit trailer (0x03000102). The F04 limits are four
port descriptors and 256 inline bytes. Descriptor dispositions are
MAKE_SEND and COPY_SEND. EL1 stamps each message from the same snapshot
as task_info flavor 15. No message includes a borrowed task pointer.
Audited large polls and bounded sends are described below.
The combined synchronous task RPC still accepts only options
3 and sends up to 112 bytes. A bootstrap_look_up2 request using options
0x03000003 and 188 bytes takes a separate opt-in path described below.

Run `bash runtime/start/check.sh`. Signed mode S reuses normal pipe
scheduling. A fork/exec writer inherits the parent's bootstrap send
right, sends its own receive endpoint via MAKE_SEND and receives a
COPY_SEND descriptor in reply. Each side checks the other's audit trailer.
A final message waits through writer exit and later task-slot reuse.
The original identity survives, its descriptor arrives dead and the old
send right fails. An invalid copyout must leave each message queued.
At both slides the old #796 kernel failed with 231 and the new kernel
exited 37. Also tested with #797 26dbdbd5 on #793. These checks exercise
guest IPC only. They do not run LaunchServices or a remote AX role read.

Original implementation. Public interface facts from the XNU sources
above and runtime/libsystem_kernel/facts/xnu-l04.json, routines 3409/3410.

### Scoped peer identity in the single-child profile

task_name_for_pid (-44) accepts the caller's own control right and a
positive PID. EL1 checks real and effective UID against the live task
or saved process contexts. This harness has one immutable guest account.
The returned send right names a dedicated EL1 receive endpoint. It
authorizes only task_info 3405 flavor 15, including on self. Neither a
PID nor a matching numeric name in another space confers that access.
Exec and exit destroy the endpoint. The lookup is limited to the current
task, suspended parent and parked process. No host processes are visible.

The signed stream test in `bash runtime/start/check.sh` checks the same
PID across exec, a live writer and its parent, repeated lookup and release,
invalid output, denied VM allocation and dyld info, short count, stale
rights and later IPC slot reuse. PIDs increase within this profile, so
this does not test recycling a numeric PID after exit. At s1 and s2 the
#800 kernel exited 212 with the extended probe. The new kernel exited
37 with 568 EL0 traps and no EL1 traps, also with #797 on #793.

Darling 2e20fd3d LaunchServices/launchservicesd/LSDMachListener.m:400
uses this lookup, reads the audit version and releases the name. To
start the listener, line 523 first requires bootstrap_check_in. The
liblaunch/libbootstrap.c call to vproc_mig_check_in2 (job.defs 402)
needs a real bootstrap service and a MOVE_RECEIVE reply. Publish
`com.apple.coreservices.launchservicesd.mach` before the first client
lookup (404). LSDMach.c:194–206 caches even a failed lookup with
pthread_once. Further requirements include Mach receive and send-death
dispatch sources, the 1000 ms registration send and drainPort's audited
MACH_RCV_LARGE poll (0x03000106). This test supplies none of those.

Original code. Trap ABI facts from runtime/libsystem_kernel/facts/
xnu-l04.json and Darling XNU 45136fd1 bsd/vm/vm_unix.c (APSL 2.0).

### Bootstrap services for one job

Set `C05_BOOTSTRAP_SERVICE=com.apple.coreservices.launchservicesd.mach`
when invoking `harness/build.sh` to enable single-child mode and a local
EL1 registry. The initial kernel service space owns the bootstrap receive
right and declares the service before EL0 starts. This lets clients queue
messages before check-in, including clients that cache the first lookup.
Only the image in trusted exec catalog slot 1 can claim the endpoint.
The launcher must put the intended listener there.

For LaunchServices, build with both names in a fresh output directory.

```sh
mkdir "$OUT"
C05_BOOTSTRAP_SERVICE=com.apple.coreservices.launchservicesd.mach \
C05_BOOTSTRAP_SECOND_SERVICE=com.apple.coreservices.launchservicesd \
sh runtime/start/harness/build.sh "$OUT"
```

Darling 2e20fd3d launchservicesd.m:72–85 resumes the named XPC listener
before LSDStartMachListener. libxpc 12de628 src/connection.m:1082 checks
in the unsuffixed service. LSDMachListener.m:523–531 then checks in the
separate .mach service and creates a loopback to the first name (default
environment, flags zero). Each endpoint has its own receive right and
queue. Both belong to catalog job 1. Duplicate declarations fail boot.

Signed X/Y probes first try the unsuffixed check-in. With only .mach
declared they exit 64 on BOOTSTRAP_UNKNOWN_SERVICE. With both names
they verify distinct receive rights, loopback delivery of a raw Mach
descriptor, the queued .mach request and cleanup of both names (exit 37).
This checks the bootstrap dependency only. The daemon starts dispatch
and scans bundles before these calls. A dynamic trace is needed to
identify the first failure of the full executable. The XPC handshake
itself uses MOVE_RECEIVE plus MAKE_SEND (connection.m:1129–1139),
which the raw guest send path does not yet accept.

The F05 server processes simple vproc requests sent to the actual F04
bootstrap right. Check-in (402, 168 bytes, options 3) moves the receive
right. Lookup (404, 188 bytes, options 0x03000003) copies a send right
and returns a kernel audit trailer. The local root supports flags 0 and
strict privileged lookup (0x88). UUID bytes are unspecified without an
instance selection. Calls require an empty reply port and space for a
success reply. Listener death removes the declaration without respawn.

Run `bash runtime/start/check.sh`. Signed B/L clients on both layouts
check the disabled profile, lookup before and after check-in, wrong
destination, unauthorized and duplicate claims, unknown names, short
buffers, queued delivery, stale sends and cleanup. They exercise the wire
ABI directly. Running LSDMachListener itself still needs dispatch and XPC,
including receive and send-death dispatch sources.

Interface facts from Darling 2e20fd3d src/launchd/src/job{,_types}.defs
and liblaunch/libbootstrap.c, plus the F05 codec. No generated MIG code
is linked into the guest.

### Privacy boundaries in the single-child listener profile

The seven Ghostty privacy requests confer no authority. C05 has no consent
broker and uses no entitlement bits for dispatch. Only the two exact
LaunchServices names above may be declared, in either order. Any other
declaration fails boot before registry allocation. Unknown lookups and
check-ins return 1102 without a service right, even for job 1.

| Request | Access path and remaining work |
| --- | --- |
| Apple Events | ARM64 uses XPC for remote targets. The peer handshake requires a receive-right transfer that C05 refuses. The separate Mach bridge is blocked as described below. Require sender and target authorization before enabling remote delivery. |
| Audio input, camera | No capture devices or capture service in this profile. A future device open and stream start both need authorization. |
| Address book, calendars, photos library | No guest provider or library broker. Ordinary guest VFS reads have no data classification. Keep private stores out of guest files and disk images. |
| Location | No position service or sensor interface. Future fixes and subscriptions need a consent decision. |

Darling 2e20fd3d CoreServices/src/LaunchServices/LSDMachProtocol.h selects
Mach only for PPC. AE/AEEvents.c:1295–1355 uses XPC on ARM64. Darling
libxpc 12de628 connection.m:1129–1143 sends MOVE_RECEIVE and MAKE_SEND
on check-in. The current descriptor restriction is a transport limitation.
Enabling XPC requires a separate policy at the provider.

LaunchServices/launchservicesd/LSDMachListener.m:185–193,293–315 bridges
between transports. A client may already possess a target or bridge right.
The single-child send trap therefore reserves event ID 0x4c534401 on **all**
ports, including loopback, returning SEND_INVALID_DEST before F04 queues
anything. This also excludes unrelated uses of that ID. Request 0x4c534400
remains available for ordinary registration. This does not inspect arbitrary
IPC, local handler calls, inherited files or other transports.

Host checks use original Apache-2.0 test vectors derived from the interface
facts above. They exercise F04 and F05 with test trap glue, without booting
a guest or testing the full frameworks.

```sh
cd runtime/start/harness
cargo test --locked --lib --features single-child
cargo check --locked --release --features child-dispatch
```

### AX registration over the Mach service

Signed A/J probes exercise the one-way registration used by Darling
2e20fd3d LSAccessibility.c and LSDMach.c. The client queues a 112-byte
request (ID 0x4c534400, MAKE_SEND and a binary property list containing
`darling-op = ax-checkin`) before listener check-in. The child checks in
with 402 and drains that port with the 16 KiB buffer and audited
zero-timeout LARGE poll (0x03000106) used by LSDMachListener.m:75–86.
A short receive reports the body size in msgh_size when capacity reaches
16 bytes. Failed copyout and short receives preserve the message, carried
right, sequence and audit snapshot. The child verifies PID and version
against task_info and uses the received right for an independent test
message. The production registration itself has no acknowledgement.

Run `bash runtime/start/check.sh` for both layouts with one and two
bootstrap names. A 0x11 send accepts up to 1500 ms. The probe fills the
queue, measures a 2 ms timeout using the guest counter, then verifies five
deliveries and an empty poll. With a suspended or parked peer a full queue
rejects a nonzero wait because this scheduler cannot park a Mach sender.
There is no timeout pseudo-receive. The signed
fixture checks wire bytes and rights directly. It does not start AppKit,
dispatch death handlers or an AX server.

### Timed Mach lookup and AX replies

In the single-child profile, a -31 receive with options 0x106 (LS lookup),
0x03000106 (audited AX reply) or 0x03000102 (retry) may wait up to
1500 ms. A zero timeout still polls. The scheduler parks an exec image on
an empty queue, restores the parent or exchanges with a parked Mach caller
and retries SVC in the original address space. Each waiting context keeps
its original counter deadline. Trap -19 releases a self receive right and
-76 returns the local right type so a provider can check for SEND_ONCE
before answering. This is cooperative scheduling. It has no preemption,
indefinite waits or simultaneous Unix worker support.

Signed P/I/K mode in `bash runtime/start/check.sh` uses three processes.
The parent registers a receive port, an exec listener validates the
registration and a second exec client requests its parent's port. The
listener validates the PID version via task_info before returning a
COPY_SEND descriptor and that version. The listener stays live through
two lookups and two AXRole exchanges. A third lookup after the parent
destroys its receive right returns process-not-found (-600), no port and
version zero even though the PID and version still match. The parent checks the live send-once
right and returns kAXErrorAttributeUnsupported. The client authenticates
that error and rejects mismatched sender and version. The test also checks
short-buffer retry, cleanup, one-shot consumption and actual elapsed time
for an empty receive.

The fixture uses canonical binary plists (16-bit PID and 8-bit version)
and the pinned AXMessage encoding. It tests transport only. It does not
start the real listener or validate a role. A live AXServerStart needs its
receive thread and CFRunLoop in the same process.

AXServerCreateElement and AXServerGetToken are local only.
AXCodec.c:561 uses hidden axElementCreate for authenticated remote
elements. Token zero names the application and cannot identify a window.

### Two parked tasks and Mach notifications

An additional stopped context lets both exec images and their parent
participate in timed IPC using the existing three address spaces.
`c05_rotate_parked` swaps both saved IPC/VFS slots alongside the C frames.
A worker adapter must rotate its saved per-process state there too.
The running task never changes during rotation. The existing exchange
and resume hooks still own teardown. A fourth process cannot start.

Trap -77 accepts the delayed SEND_POSSIBLE request used by libdispatch
for send death (66, sync 0) and DEAD_NAME (72, sync 0 or 1). The eight
watch slots hold send-once rights in the corresponding EL1 service space.
Cancellation and replacement return the previous right. Before EL0
resumes, a dead watched name produces one kernel-stamped message with
an extra dead-name reference. A full queue defers delivery. Dropping
the final send reference instead produces PORT_DELETED. This subset
supports send-only names. No send-possible arming or dispatch worker
upcall is provided.

The P/I/K test verifies cancellation, invalid output memory, replacement,
a live registration, death of the provider port and process exit of the
listener. It checks notification ID, kernel trailer, name and reference
counts. Interface facts from Darling XNU 45136fd1 osfmk/mach/notify.h,
osfmk/ipc/mach_port.c and libdispatch src/event/event_kevent.c.

### Child exec in the QEMU harness

Use trusted, fresh `tstart --verify-signatures` output directories built
for the same C05 profile. Build an optional catalog with
`python3 -I tools/execpack.py catalog.bin OUT1 OUT2` and add
`-device loader,file=catalog.bin,addr=0x50000000,force-raw=on` to the
512 MiB QEMU command for the single-child kernel. Keep the parent frames
at the default 0x48000000. The catalog takes up to eight unique absolute
paths from the main handoffs. Like the boot descriptor it is a trusted
test input. The packer does not authenticate files or recheck signatures.
Do not load untrusted snapshots.

A fork child may execve (59) once. The kernel copies up to 256 arguments,
256 environment entries and 64 KiB of combined strings before switching
address spaces. Both vectors must be terminated and argv must be nonempty.
The first exec uses frames at 0x4a000000 and a 32 MiB pool at 0x4c000000.
The second uses frames at 0x5e800000 above the catalog and a pool at
0x4e000000. Each gets a new Mach namespace, reset TLS and FP state, and the
selected image's signing status and Apple strings. Open descriptions
survive except for close-on-exec slots. The parent resumes on normal exit.
In the single-child profile, stat64, lstat64, fstatat64 and access
expose exact catalog paths as execute-only regular entries on device 3.
Their inode is the one-based catalog slot. They have no readable byte
stream and report zero size. F01 still handles ordinary file metadata.
Bash performs PATH search in user space. Set `PATH=/bin:/usr/bin` in
the guest or supply `--env PATH=/bin:/usr/bin` at launch. With a catalog
containing /bin/ls, try `ls sample`, then `PATH=/usr/bin` and repeat
to check that a missing candidate is rejected. No basename fallback,
directory enumeration of the catalog, shell scripts, disk loading or
second exec in the same child is implemented here.

For nonlocal jumps, sigreturn (184) supports only UC_SET_ALT_STACK and
UC_RESET_ALT_STACK. These update the initial thread's on-stack bit without
reading a context. A read-only sigaltstack (53) query reports this bit and
SS_DISABLE. Installing an alternate stack or restoring a signal frame
returns ENOSYS. The harness does not deliver signals.

All C05 harness profiles route numeric sysctl (202) to F02's guest
platform table. The harness checks the MIB and length pointers with
the active EL0 mappings. CTL_HW/HW_PAGESIZE returns a four-byte integer
(16384). Size-only queries, short buffers and denied writes use F02
negotiation. Unknown MIBs and unsupported identity queries return ENOSYS.

The test kernel serves read-only csops (169) STATUS (0) for
PID zero or its own PID. It copies exactly four bytes, rejecting unknown
PIDs, short buffers and invalid memory. Other operations return ENOSYS.
The trusted test snapshot carries only launch-time flags. It provides
no ongoing instruction-fetch checks or live signing state. This test
does not establish signer trust or a production signing policy.

`tools/verified.py` links a signed main and fixture dylib, runs them at
two slides, and checks unsigned main, default, aliases-only and separate
main and dylib tamper refusals.

Only signed dylibs in this verified aliases mode may carry a single
16-byte `LC_SEGMENT_SPLIT_INFO` command. Its payload must fit the unique
file-backed `__LINKEDIT` range and stay outside the signature. K08 checks
the covered bytes. C03 slides whole images together and never interprets
the split-segment payload or uses it to make extra writes.

For verified aliases launches the planner resolves libSystem's `_exit`
with the same provider search as a normal bind. The loader requires a
complete aligned instruction inside the final provider's file-backed
executable segment and recomputes the plan before mapping. The harness
uses the executable range containing that address for exit attribution.
If libSystem is present but does not supply `_exit`, startup fails.
Only an absent libSystem permits the existing raw exit fallback.

Verified aliases launches also resolve `_tirol_tlv_register` once per
bootstrap provider using the same planner. The plan must match exactly.
The registration function must lie in that provider's own executable
mapping. Missing or foreign registrars leave a zero call target so the
guest reports `tlv_unregistered_image` before running constructors.

In the C05 QEMU harness, verified aliases launches set bit 1 of descriptor
word 6. EL1 builds K10's two commpage frames from guest CPU registers and
the single-CPU, 512 MiB virt configuration. It maps them read-only and
non-executable at EL0, enables virtual counter reads and leaves tracing
disabled. The harness has no RTC input and uses K10's zero boot time.
The two kernel-owned frames are outside the descriptor page count.
The launcher rejects user mappings and stack guards in K10's nesting
region. Rebuild both tstart and harness/kernel.elf together.

Bit 2 requests the initial thread on verified aliases launches. Only with
that bit set does descriptor word 14 hold the TSD address. A06 maps a
zeroed RW/NX granule at the F08-4 probe address and refuses collisions.
The pthread starts at the page base. Its inline TSD starts 0xe0 bytes
later, with slot 0 pointing back to the pthread and space for 512 slots.
The offset matches L01 and the observed Darling pthread initializer. EL1 supplies slot 3 with an F04 send right for the
sole thread and installs TPIDRRO_EL0. EL1 retains the receive right in a
separate space for this boot. Thread self (-27), task self (-28) and
port deallocation (-18) use that same IPC state. This harness supports
one thread and no thread-port messages. L01 uses the remaining TSD
slots for registered TLS images. Rebuild the host tool and kernel together.

For fixed anonymous RPC 4811 requests the harness supports one aligned
16 KiB launch page with OVERWRITE and PERMANENT, null object, zero offset
and copy, default inheritance, a mask up to 0x3fff and current and maximum
RW. The existing private RW/NX frame outside the VM arena is zeroed in
place and marked permanent. It cannot be replaced again or deallocated.
This path rejects a reply overlapping the target and checks reply space
before changing memory. It grants no new permissions. Other fixed mappings
remain unsupported.

For an originally writable, non-executable launch page outside the VM
arena, including a page made permanent above, vm_protect (3803) and mach_vm_protect
(4802) accept a one-page aligned request with set_maximum true and
VM_PROT_READ. EL1 lowers the current permission to at most read-only,
preserves inaccessible pages and records the ceiling in software bit 57.
Subsequent mprotect calls cannot restore write access, even after PROT_NONE.
A short receive or a reply overlapping the page cannot change protection.
The signed RPC fixture checks rejection, data preservation, neighboring
writes and separate write faults on original and replaced pages.

The verified harness allocates Mach reply ports through F04 (-26). Its
synchronous -31 path checks the task send right, empty reply receive right,
message shape and user buffer permissions. It handles anonymous
`mach_vm_map` (4811) with an alignment mask, null object, zero offset and copy,
ANYWHERE plus an optional tag, current RW, maximum RW or ALL and default
inheritance. Placement starts at the page containing the hint or the arena
base, whichever is higher, then retries from the base. Each candidate
start must satisfy the next power of two at least as large as mask + 1,
with a minimum of 16 KiB. Overflowing alignments are rejected. The harness maps fresh zeroed 16 KiB frames RW/NX on demand
from a private 32 MiB pool. A normal launch has a 32 MiB virtual
window starting at 0x120000000. Exec images retain a 256 MiB window.
A verified standalone launch using the large descriptor reserves 512 MiB
at that address, ending at 0x140000000. The launcher excludes image
mappings and stack guards from the window. Rebuild tstart and the kernel
together for this larger reservation. A small launch packed with `--large-store`
still uses the normal descriptor and window when its frames fit.
For requests below 128 MiB, the allocator first tries the first 128 MiB
with the hint and then from the base, before searching the whole window.
This keeps a large aligned range free when small hints are scattered.
Reservations occupy address space immediately. A first data access or
checked user copy claims a zeroed frame, subject to mprotect. This lets
malloc reserve a 128 MiB aligned region without consuming 128 MiB of RAM.
There is no paging to disk. Exhausting the 32 MiB resident limit faults
the guest on direct access or fails a checked user copy.
LP64 vm_allocate (3801) and mach_vm_allocate (4800) share the same
arena and accept tagged ANYWHERE requests. Zero-length allocation
returns address zero. LP64 vm_deallocate (3802) and mach_vm_deallocate (4801)
round out to whole pages within this arena. Holes and zero length are
allowed. The harness invalidates translations and clears the backing before
reuse. Requests crossing the arena boundary or releasing the synchronous
reply buffer are unsupported, as is fixed placement.

With an initial thread, BSD gettimeofday (116) writes any requested LP64
timeval, zero timezone and absolute counter sample in that order. The
PL031 supplies Unix seconds at startup with one-second precision. Elapsed
time comes from CNTVCT_EL0 and CNTFRQ_EL0. The clock probe sets a known
QEMU RTC date and checks both slides, nullable outputs and EFAULT.

The default profile uses F01 for read-only open (5, 398), read (3, 396),
stat (338, 339, 340, 470), fchdir (13), lseek (199), umask (60), mkdir (136)
and close. Directory creation uses the process mask and lasts for one boot.
Console seeks return ESPIPE. Console fstat reports a
character device with a 4096-byte preferred transfer size. A closed and
reused slot reports the replacement file. Reads copy up to 4096 bytes per call
and advance the offset only after successful user copyout. Positional reads
(153, 414) use the same limit and leave the offset unchanged. The ordinary
filesystem starts empty. To seed the public test file at `sample/message`,
run `C05_SAMPLE_FILES=1 sh harness/build.sh OUT` with an existing output
directory. Guest paths never reach the host filesystem.

On F01 files and directories, fstatfs64 (346) returns the 2168-byte Darwin
volume record with live block and node counts. The case-sensitive RAM root
reports local and root flags, without volume-relative object lookup.

Directory reads (344) return complete Darwin arm64 records for dot, dot-dot
and the F01 entries in creation order. Each call stages at most
8192 bytes. Buffers of 1024 bytes or more reserve the final four bytes
for EOF flags. The open file offset advances only after copyout succeeds.
Read-only open accepts O_DIRECTORY, O_NONBLOCK and O_CLOEXEC.

Bulk reads (461) support the K05 common mask 0x8200000b (returned attributes,
name, device, object type and file ID), optional file link count and options
0 or FSOPT_PACK_INVAL_ATTRS. Other masks return EINVAL. Records come from
the open F01 directory, omit dot entries and use 8-byte alignment. A short
first record returns ERANGE and failed copyout leaves the position unchanged.

The default harness captures serial bytes and returns EOF on stdin. Its F01
streams report zero queued input for FIONREAD. TIOCGETA and TIOCGWINSZ
return ENOTTY without writing user memory. Closed slots return EBADF.

In the default profile, BSD write (4) and write_nocancel (397) share the synchronous serial path.
Both accept up to 4096 readable bytes on stdout or stderr. The harness
returns EBADF for other descriptors and EFAULT for invalid or oversized buffers.
With the initial thread installed, close (6) and close_nocancel (399)
release F01 descriptor slots. Both write calls check that their stream
is still live. Each boot starts with its own console descriptors.
There is no thread cancellation.

The single-child profile also exposes F01 writable open, dup (41),
dup2 (90), chdir (12) and fcntl (92, 406), including F_GETPATH.
A child inherits the working directory and can change its own without
moving the parent. Writes follow the descriptor to a
console or a regular file. File writes stage up to 1024 bytes and
return the actual count, so callers must handle short writes. Catalog
images remain execute-only. Creation, truncation and append affect
the shared in-memory filesystem for this boot. The signed child probe
saves stdout, redirects it, tests bad copyin, appends, reads back and
truncates. The parent checks the resulting file and its own streams.

For raw console input, build with `C05_SERIAL_STDIN=1 sh harness/build.sh OUT`
and connect QEMU virt with `-monitor none -serial stdio`. This can be combined
with `C05_SAMPLE_FILES=1`. A nonempty read or read_nocancel on live console
stdin validates one writable byte before waiting for a PL011 receive byte.
Each call returns at most one byte. A UART receive error yields EIO.
FIONREAD on this input returns ENOTTY. There is no line editing, translation,
echo or terminal job control. Closing the host input stream does not signal
EOF to the guest. Send an explicit exit command and bound automated runs
with a timeout. The verified probe sends two bytes through QEMU and checks
both read calls, a zero-length request, failed copyout and closed stdin.

BSD mmap (197) accepts a null address, nonzero length, read/write,
MAP_PRIVATE | MAP_ANON with optional MAP_UNIX03 and offset zero.
Following kernel/vmapi, fd can be -1 or a VM tag in the high byte
with all other bits clear. Tags are accepted without accounting.
The harness uses the first free run of 16 KiB pages in the Mach VM arena.
Unsupported forms return ENOTSUP. An exhausted arena returns ENOMEM.
BSD munmap (73) accepts page-aligned starts and rounds nonempty lengths
up within the arena. Reuse zeroes the backing pages. There is no file
mapping or executable mapping. The signed RPC fixture checks a 256,000
byte buffer alongside a Mach allocation in both ordinary and sparse arenas.
On a large launch it holds an aligned 128 MiB Mach allocation while
reserving a second 128 MiB via tagged mmap. It checks exhaustion,
endpoint access, release, and zero fill on reuse.

BSD mprotect (74) supports NONE, read and read/write on pages initially
mapped RW/NX. Write implies read. EL1 checks the full page range before
changing access bits and invalidating translations. PROT_NONE retains the
frame and denies EL0 access. Neither text nor initially read-only pages
can acquire write permission. There is no executable upgrade.
The synchronous mach_port_destroy RPC (3205) removes all rights named
by the caller in its own task. Receive destruction also drains queued messages
and converts other tasks' send rights to dead names. The harness rejects
destruction of the active reply port and checks space for the reply before
changing any rights.

The signed CoreText probe next needed mach_port_extract_member through
CoreFoundation. Task RPCs 3226 and 3227 and traps -22 and -23 share the
kernel membership table. Trap -16 supports local receive rights and sets
and checks the output address before allocating a name. RPC 3211 snapshots the current
members into one fresh arena page, or returns a null address for an empty
set. The caller releases the array with vm_deallocate. The RPC fixture
checks a short reply, extracts every returned member, frees the snapshot
and checks the empty set on both slides. The Unix probe inserts guarded ports created with
flags 0x31 through RPC 3226. Stale names 2 and 8 return KERN_INVALID_NAME.

In the single-child profile the existing mach_msg poll and timed receive
forms also accept task-local sets. Each attempt scans the current member
snapshot in name-slot order for the first nonempty queue. The returned
header identifies that member. The signed # case in tools/child_worker.py
receives an audited peer reply through a set, removes and reinserts a
member with queued data, and checks short buffers and copyout faults.
No fairness across simultaneously ready ports is guaranteed. Kevent
registrations still require individual receive rights.

CoreFoundation first creates a send right on its run-loop receive name.
Trap -21 accepts MAKE_SEND for that same local name in the caller's task.
Other dispositions and different names remain unsupported.
CoreFoundation then configures the port for one queued message.
RPC 3218 accepts MACH_PORT_LIMITS_INFO and checks the count and packed
length before changing that port. The 112-byte buffer fits the 17-word
interface maximum. Other attribute flavors return KERN_NOT_SUPPORTED.

RPC 3223 returns the caller’s fixed IPC table for CoreFoundation’s process
port count. The 33 rows include reserved slot zero and unused slots. Each
active row carries a generation-tagged name, right bits and user references.
Object identifiers and internal links are zero. The second descriptor is
empty because this table has no overflow tree. The guest checks a short
receive, snapshot independence and release via vm_deallocate.

By default, task_get_special_port (3409) finds bootstrap port (4) unset,
so the reply carries one null send-port descriptor. Other selectors return
KERN_NOT_SUPPORTED. The task RPC probe
checks invalid rights, malformed input, short output, exhaustion, isolation,
zero-fill and page permissions at two slides.

Host self (-29) supplies an F04 send right distinct from the task and
thread rights. Only a live host right can query host_info (200) for
HOST_PRIORITY_INFO (5). Its eight values describe Darwin priority levels.
The single-thread harness has no priority scheduling. The client probe
checks the full reply, undersized count and receive buffer, unknown flavor,
wrong destination and the last send reference being released.

For cross-checkout comparisons, use the SHA256 of `kernel.bin` in
`result.json` with a matching toolchain. The harness remaps Rust source
locations to `/triol` because panic paths can appear in read-only data.
The harness uses one Rust codegen unit per crate so checkout-dependent
crate hashes do not reorder functions across archive members.
The flat binary omits ELF metadata, including local symbols and the size
of zero-filled sections. Keep the separate ELF hash for the actual QEMU
input and compare the segment layout when investigating a discrepancy.

For verified aliases, the apple vector also carries `main_stack` as four
comma-separated hexadecimal numbers. The stack top and usable byte count
exclude the guard. The reservation base and total bytes include the guard.
Both pairs come from the same mapping used to construct the argument block.

The host's SYSTEM_CLOCK service (206) issues a send right for
clock_get_time (1000), using the ARM virtual counter and its frequency.
Task semaphore_create (3418) supports eight simultaneous FIFO counting
semaphores. Signal (-33) increments the count and wait (-36) consumes a
permit. An empty untimed wait returns KERN_NOT_SUPPORTED. Mach trap -38
takes a port, relative seconds and nanoseconds in w0, w1 and w2. It rejects
nanoseconds >= 1 billion with KERN_INVALID_VALUE (18) before consuming a permit. With no permit it
returns KERN_OPERATION_TIMED_OUT (49) immediately for a zero interval.
For positive waits up to one second a lone thread polls the
ARM virtual counter in EL1, rounding fractional ticks up. Longer blocking
waits and positive blocking waits with a live cooperative peer return
KERN_NOT_SUPPORTED (46). No peer wakeups or clock alarms are implemented.
The signed RPC fixture in tools/verified.py checks invalid and stale names,
permit consumption, zero and over-limit intervals and a 5 ms lower bound.
EL1 retains the receive endpoints and reuses semaphore slots only after
the last guest right is released. The probe checks clock progress, right
lifetime, independent counts, exhaustion and failed reply copyout.

For verified aliases with a legacy `/usr/lib/system/libdyld.dylib`
lookup section, supply the `guest/build.sh` output `dyld-lookup` as
`/usr/lib/dyld`. The ordinary interpreter retains the original page count
and refuses this extension. TSH0 flag 4 appends a little-endian u64 slot
address and u32 platform after the interpreter path terminator. Flag 8
requires flag 4 and inserts four little-endian u64 addresses for libdyld
program globals immediately after the platform. Next comes a byte count
of Objective-C events, that many three-byte records (image
index and constructor counts before and after the image), and one NUL-terminated
path per planned image in header order. Rebuild the launcher and
lookup interpreter together when regenerating snapshots.
The launcher verifies the second pointer of the unique writable,
file-backed `__DATA,__dyld` section is empty and free of fixups.
If libdyld supplies any of `_NXArgc`, `_NXArgv`, `_environ` or `___progname`,
all four must resolve to that image in the same plan, in that order. Each
cell must be aligned, disjoint, initially zero and free of fixups in writable
regular or zero-fill data. Startup populates these cells with the argument
count, argument vector, guest environment vector and basename of argv[0].
Initializers receive pointers to the same cells through their fifth argument.
The 16-byte lookup section also works without these exports, using local
startup variables. A 56-byte section must contain a complete LP64 ProgramVars
record. The launcher compares its four relocated pointers with the exports
and fills only the empty, fixup-free header cell with the main Mach header.
Other section sizes are unsupported.
Before TLV registration and constructors the EL0 interpreter installs
its lookup function in the second __dyld slot. The interpreter checks each image path, kind and Mach header against
the store before exposing `__dyld_get_all_image_infos` and
`__dyld_process_is_restricted`. The latter reports C05's store-only
search policy. Environment variables cannot redirect library loading.
This does not imply SIP, a credential transition or entitlement support.
The exact lookups `__dyld_image_count` and `__dyld_get_image_name` enumerate
the validated program images in handoff order, starting with the main
executable. The interpreter and unused store entries are excluded. Paths
remain valid for the launch lifetime. Out-of-range indices return null.
The version 16 list describes this fixed launch, with platform from
the main executable, zero timestamps for in-memory files and no shared
cache. Calls to `__dyld_get_shared_cache_range` return null and leave the
length untouched, including during image callbacks. With no cache there
are no cached images to override, so the override query declared in the R01 shim returns false. The initialization byte becomes true after all initializers return.
Standalone verified lookup launches expose this same live record via
task_info (3405, TASK_DYLD_INFO 17, five words). The interpreter keeps
the 328-byte list in a zero-fill `__DATA,__all_image_info` section.
When there is room beyond the declared payload, tstart places its slid
address in the final eight bytes of the read-only 16 KiB handoff page.
EL1 snapshots the address at launch and checks the writable range.
The reply reports the record address, size and LP64 format. A full
handoff without this space, an absent section, other flavors and
single-child kernels leave this query unsupported. Rebuild tstart,
dyld-lookup and the harness together. The signed fixture compares the
pointer during initialization and in main, and checks short counts,
short receives and an unsupported flavor.

The exact `__dyld_darling_fork_prepare` lookup records the current thread
port name before a fork attempt. The interpreter releases both temporary
send rights. The fixed image set has no dynamic loader locks to transfer.
The child-side `__dyld_fork_child` hook clears the inherited preparation
record. This interpreter caches no task right.

The exact `__dyld_is_memory_immutable` lookup recognizes nonempty ranges
wholly contained in one permanently loaded, readable, nonwritable program
segment. It uses the launch slide and the original TST0 Mach-O segment
commands. No caller bytes are read. It conservatively returns false for
cross-segment spans, writable segments (even if later protected), the
separate interpreter, non-image memory, null and overflowing ranges.
This lets dispatch decide when it must copy a string. The signed lookup
fixture checks main and dylib headers, code, literals, stack, mutable
globals and both ends of a text segment before and after initialization.

The exact `__dyld_image_path_containing_address` lookup returns the
verified launch path for an address in a mapped program segment, including
writable Objective-C class data and zero-fill storage. It uses the same
segment walk with a one-byte range and skips zero-protection guards.
The returned path lives in the read-only handoff. Null, stack, interpreter
and out-of-image addresses return null. The signed fixture checks all
three images on both slides, including the provider's writable data.

The lookup interpreter also supports borrowing a dylib already in this
fixed closure. `__dyld_dlopen_internal` matches its exact launch path
and accepts Darwin LAZY or NOW, optionally GLOBAL and NOLOAD. The
closure is already eagerly bound. No new mapping, promotion, search or
initializer replay occurs. `__dyld_dlsym_internal` follows the image's
original export trie in TST0, adding the Mach-O underscore to the C name
(1023 bytes maximum). Only direct strong regular definitions in that image
are supported, including ld64 prefix terminals. Weak definitions, other
symbol kinds, dependency traversal, special
handles and alternate paths are outside this profile. Failed opens and
lookups return null. On this single startup thread, `__dyld_dlerror`
returns the most recent open, lookup or close failure once, then null.
The next successful handle operation clears any unconsumed error.
The static messages identify the operation without retaining caller
strings. There is no per-thread storage for concurrent callers.
`__dyld_dlclose` balances
opens on the single startup thread and leaves the image mapped.

The signed fixture opens two libraries before and after initialization,
calls a resolved function and checks data, prefix collisions, wrong-image
symbols, invalid handles and balanced closes on both slide sets. It
covers classic dyld info and a separate chained-image export trie.

For an exact bound Mach header, `__dyld_dladdr` returns the verified
store path, the header as both base and symbol address, and
`__dso_handle`. Other addresses, including interior pointers and the
separate interpreter, return zero without modifying the output.
Registration via `__dyld_register_func_for_add_image` synchronously calls
each observer once per bound image, in launch order, with its mapped header
and slide. Nested registration has its own cursor. The interpreter is outside
this list. The image set is fixed for the process lifetime, with no later
loads, unloads or general symbol lookup.

CoreFoundation registers a removal observer while initializing CFBundle.
The exact `__dyld_register_func_for_remove_image` lookup accepts the same
callback signature. Only additions replay the launch set. There are no
removal events, so neither subscription needs storage after registration.
A loader supporting unloads must retain observers and notify them after
terminators and before unmapping. The signed guest checks registration
during initialization, during add callbacks and from main on both layouts.

The exact `__dyld__NSGetExecutablePath` lookup returns the path of the
first verified executable in the read-only launch handoff. It does no
filesystem canonicalization. A short buffer receives no partial copy.
The size output then includes the trailing NUL. A successful copy leaves
the supplied capacity unchanged. Both slide layouts exercise a different
argv[0], a size query, one byte short, exact fit and the 1026-byte buffer
seen in CoreFoundation's process-path query.

`__dyld_objc_notify_register` reports images containing
`__objc_imageinfo` in a segment starting with `__DATA`. The mapped
callback receives a nonempty batch in dependency order. The init
callback runs at each image’s constructor boundary, including for images
without constructors. Registration replays only fully initialized images,
excluding an image whose constructor is still running.
The launcher verifies that its dependency walk reproduces the planner’s
constructor order. No unmap events occur in this fixed image set.

Verified C05 startup routes BSD getentropy (500) through K10. The guest
uses RNDR only when the virtual CPU advertises FEAT_RNG. K10 rejects
requests above 256 bytes and returns errors for unavailable or failed
sources. EL1 checks the entire destination before copying any bytes.
The guest probe checks the carry flag, EINVAL, EFAULT, zero length,
independent full-size reads and boundary bytes without logging samples.

### Disposable ext2 disk for the child profile

Build with `C05_EXT2=1 C05_SERIAL_STDIN=1 sh harness/build.sh OUT`.
This enables the single-child profile. Use one CPU and one exclusive,
trusted, disposable ext2 image in the [driver's supported format](../../drivers/ext2/README.md).
Add these QEMU arguments to the usual signed launch and boot catalog.

```
-global virtio-mmio.force-legacy=false
-drive file=guest.img,format=raw,id=d,if=none
-device virtio-blk-device,drive=d
```

EL1 reserves the 16 KiB virtio-mmio page at 0x0a000000 in all address
spaces. The boot CPU claims the device once. The driver enumerates root
regular files and stages their bytes in F01 under `/disk`. Read-only
volumes are refused. Names and contents are preserved, with F01 permissions
during the boot. Directories on disk are skipped.

Only normal exit of the initial process saves changed and new files.
Look for `C05 K ext2 saved` before accepting the result. Child exit,
reset and faults do not save. There is no deletion, metadata sync or
crash recovery. F01 limits each file to 32 KiB. Nested directories in /disk
fail the save before writing. A device or capacity error can leave a
partial set of updates. Check or discard the image after any error.
Paths outside /disk remain temporary. Disk execution is unsupported.

Run `C05_TEST_DISK=1 bash check.sh` with e2fsprogs on PATH. Two signed
boots test a 32 KiB file, redirected child output, truncation of an existing file,
fresh-boot readback, unchanged neighbors and a byte-identical second disk
after a read-only workload. The test creates its own temporary image.

### Single-task Unix streams

Set `C05_UNIX=1` when running `harness/build.sh OUT` to route signed
launches with an initial thread through K06. The normal harness still
reports ENOSYS for socket. This opt-in kernel has a private /tmp, one
32-slot K06 descriptor table and no NIC. K06 stores F01 handles behind
guest descriptors. File operations translate the handle before entering
F01. SCM_RIGHTS duplicates a reference to the open file description so
a queued descriptor survives unlink and sender close. EL1 has 8 MiB of
stack for construction of the fixed socket tables.

In this profile (including display), Darwin getrlimit (194) reports the
K06 table capacity as both soft and hard limits for RLIMIT_NOFILE (8),
including the POSIX form (0x1008) used by libc for _SC_STREAM_MAX.
Other selectors return EINVAL. The kernel checks the full 16-byte output
before copying. The default profile and setrlimit still return ENOSYS.

The Unix profile exposes the ARM virtual counter through mach_absolute_time
(-3). mach_timebase_info_trap (-89) returns the K10 reduced ratio for
converting these ticks to nanoseconds. The signed probe brackets a trap
with direct counter reads and checks the ratio against CNTFRQ_EL0.

Run-loop ports in the Unix and single-child profiles use the same Mach
name space and port sets as the task RPCs. The dispatch subset of mach_port_construct
(-24) accepts a strict context guard with a local send right and an
optional queue limit. mach_port_destruct (-25) checks the full guard
and accepts a send delta of zero or minus one. Guard mismatches return
an error without raising a guard exception. Ordinary destroy cannot
remove a guarded port. The child profile also rejects dropping a guarded
receive right via mod_refs. Guard records switch with the task and are
discarded with its name space. The signed child_worker.py mode `%` probes
the dispatch 0x31 options with a zero limit through MIG 3226, including
duplicate membership, same-name guards across fork, teardown and rollback.
The original probe uses the ABI sources in PROVENANCE.json and the observed
CF trap arguments. The same probe inserts a timer alongside the guarded
port, checks independent deadlines for equal names across fork, and
cycles through timer destroy, task RPC destroy and receive-right removal.

Both profiles implement the mk_timer subset that creates a receive right
(-91), arms or replaces an absolute virtual-counter deadline (-93),
cancels and returns the prior unexpired deadline or zero (-94), and
destroys the timer (-92). Leeway (-95) remains unsupported. Each timer
keeps one pending expiration. Cancellation preserves a due notification
and repeated expirations coalesce until successful delivery. The child
profile accepts CF polling (0x07000906) and waiting (0x07000806) on direct
rights and sets. Queued messages take priority over timer notifications.
The 68-byte AV trailer carries the sender audit token and receive context.
An empty poll leaves memory untouched. Short LARGE receives report the body
size. Timed retries preserve the caller deadline, rechecking membership
and expiry after handoff. With no runnable peer, a CF wait requires an
armed timer within one second. The signed # fixture checks direct 0xc00
polls, guarded membership, deadline ordering and copyout rollback.

In the Unix profile, receive-only mach_msg (-31) accepts zero-time polls (0x102, 0x07000906)
and the CFRunLoop wait (0x07000806) with zero send size and notify name.
An empty poll returns MACH_RCV_TIMED_OUT without writing the buffer.
Invalid names return MACH_RCV_INVALID_NAME. The earliest timer on the
right or in the set supplies a 48-byte expiration message with an 8-byte
or 68-byte format-0 trailer. The long trailer identifies the kernel sender
with security words (0, 1), eight zero audit words and no label.
An undersized or unwritable buffer leaves it pending.
Delivery is synchronous. EL1 spins only for a wait within one second of
the deadline. Longer waits, waits without a timer and ordinary queued
traffic remain unsupported. This does not provide scheduler wakeups.

Darwin kqueue (362) allocates in the same descriptor table as sockets
and files. The default Unix profile connects kevent64 (369) and
kevent_qos (374) to K04 for EVFILT_USER only, up to 64 registrations.
Each call takes all eight saved argument registers. K04 retains the
registrations until deletion or descriptor close. A wait that cannot
complete immediately is cancelled with EAGAIN. No worker thread is
started. Workq requests return ENOTSUP. For other filters, K04 reports
ENOTSUP in an EV_ERROR record when an output slot is available, or as
a syscall error otherwise. This lets a mixed changelist register USER
events even when an unsupported filter is rejected. A bad guest address
still returns EFAULT. The signed test covers the EVFILT_MEMORYSTATUS
change seen in libdispatch, including KEVENT_FLAG_ERROR_EVENTS. It does
not simulate memory pressure or claim subscription success. Classic
kevent and kevent_id remain unsupported. Queue descriptors support
close and close-on-exec flags, not file I/O, duplication, descriptor
passing or poll. Their private file tag is outside the F01 fd range.

The signed Unix probe checks both record formats, including one-shot
and clear behavior, invalid addresses, unsupported operations, and
closing and reusing a slot with a pending event. On the previous
Unix kernel it exits 61 at queue creation. This probe is separate
from the HIToolbox client that trapped in libdispatch queue setup.

Darwin poll (230) uses the F07 event hub with K06 Unix stream readiness.
Up to 32 pollfd entries can observe pending accepts, queued bytes, peer
buffer capacity and half-closes without consuming data or rights. Negative
descriptors are ignored, closed slots report POLLNVAL, and arrays containing
open F01 files return EOPNOTSUPP. Zero-timeout scans may return zero.
If no entry is ready and the timeout requests a wait, the single-task
profile returns EAGAIN, including for an infinite timeout.

The Unix profile routes bsdthread_register (366) through K01 once per
process. The signed CoreVideo trace supplied a 52-byte packed record with
TSD at byte 224 of the pthread and the thread port at byte 24 of the TSD.
K01 reports its 56-byte layout but limits reads and writes to the caller's
record. The signed Unix fixture checks a guard immediately after byte 52,
inaccessible addresses, a version mismatch and a second registration.
C05 returns a zero feature mask and does not advertise priority controls. Only the worker profile below enables creation and termination.
The separate K01 dispatcher retains its own feature mask.

### Cooperative worker

Set `C05_WORKER=1` on harness/build.sh to opt into one detached or reusable
worker alongside the initial thread. This enables the Unix profile.
After the first thread syscall the F03 scheduler rotates runnable
threads at completed SVC boundaries. There is no timer preemption.
CPU-bound code and blocking kernel paths can starve the other thread.

K01 handles custom-stack creation (360), worker termination (361) and
thread identity (372). The main thread cannot terminate alone. Each thread has
a dedicated F04 receive right and its own integer, FP/SIMD and TLS state.
The worker starts at the registered trampoline. Failed TSD writeback
discards the worker, and termination releases the receive right and
clears inactive FP and TLS state before slot reuse. Joins, semaphore termination, fair-share mutexes and per-thread loader
errors are outside this experiment.

The same slot supports K01 workq_open (367) and workq_kernreturn
(368) for one thread request (0x20) and thread return (4). The registered
workqueue entry gets a guarded anonymous stack. Return parks the worker
until the next request reuses its stack and port. The idle worker retains
the slot until process exit. Requests while busy fail with ENOMEM.
There is no manager, workloop delivery or QoS scheduling.

The worker profile enables K04 EVFILT_TIMER in addition to EVFILT_USER.
Only the workqueue thread can park on a blocking descriptor-based
kevent_qos. The harness saves one pending call and resumes it without
reapplying the changes. Timer deadlines use the guest counter and Mach
timebase. The scheduler checks events at syscall boundaries and during
bounded sleeps when neither thread can run. A CPU-bound main thread can
still delay the worker. The signed fixture checks reuse flags, thread-local
state, a user trigger from main and EBADF on close. It arms an absolute
Mach one-shot both in the worker call and from main after the worker
parks. K04 accepts the leeway hint and fires at the deadline. A second
immediate poll must be empty.
This alone does not establish delivery of future Dispatch callbacks.

Mach wait-until (-90) accepts an absolute virtual counter deadline no
more than one second ahead. Past deadlines succeed immediately and longer
requests return KERN_INVALID_ARGUMENT. F03 parks the caller and checks
deadlines at syscall boundaries. If neither thread can run, EL1 spins to
the earliest deadline. This has no signal interruption or timer preemption.
It does not implement Darling private syscall 60002.

The same profile parks a single private condition waiter per address
(psynch_cvwait, 305) with one outstanding ticket, a released or
first-fit mutex and a positive relative timeout below one second. The timeout
returns ETIMEDOUT with ECVCLEARED. A matching broadcast (303) instead
returns the one-ticket update and cleared bit to the broadcaster and
zero to the waiter. No wake is stored for a future waiter. Unmatched
broadcasts, shared waits and indefinite waits return ENOSYS.
One private first-fit mutex waiter (301) parks until the peer consumes
the same ticket with a drop (302) or the mutex release in 305. User space
retries its own acquire. An exiting peer interrupts the waiter. No
preposted unlocks, priority inheritance or multi-waiter queues are modeled.
The raw signed test checks both drop paths, peer exit, timeouts, wrong addresses and generations,
invalid durations, and broadcast delivery. This is not a general psynch
implementation.

`tools/worker.py` uses the same signed fixture with the Unix and worker
kernels. It expects 78 with creation disabled, then 37 after 36 worker
lifetimes on each slide. It checks missing registration, bad stack and
TSD, capacity, start arguments, thread identity, thread ports and
preservation of D20 and the two TLS registers. It also checks expired and
oversized deadlines, and a worker waiting and exiting while main sleeps.
This is a raw syscall
test. It does not establish libpthread or display callback behavior.

The signed HIToolbox queue probe reached workq_kernreturn (368)
after registering a user event. In this single-task profile the
WQOPS_SETUP_DISPATCH operation (0x400) accepts the 24-byte version 2
configuration with zero flags. It copies the serial number and label
offsets into task storage. An identical registration is idempotent.
This profile rejects changes with EBUSY, malformed records with EINVAL
and inaccessible records with EFAULT. The signed Unix fixture mutates
the original buffer to check that the first registration survives.
This is metadata only. workq_open, thread requests and worker scheduling
remain unsupported. A successful registration does not establish that
the main event loop runs.

Only AF_UNIX streams are enabled. K06 owns socket names separately
from the filesystem. There is no prebound compositor or host socket.
The single-task harness returns EAGAIN when K06 requests a wait and
reports EPIPE without signal delivery. Serial input and fork/exec
builds cannot use this profile.

`tools/unix.py` runs from check.sh. It boots the same signed client
against both kernels at two slide sets. The default kernel returns
ENOSYS. The Unix kernel checks an absent listener, connects a client
and server, and transfers an unlinked buffer via sendmsg and recvmsg.
After the sender closes its handle, the receiver reads the pixel and
checks peer EOF and descriptor closure. This tests transport only.

### One-frame Wayland test

From runtime/start, create an output directory and run
`C05_DISPLAY=1 sh harness/build.sh OUT`. This opts into the Unix profile
and starts the X01 software compositor inside EL1. For a libwayland
client set the guest's `XDG_RUNTIME_DIR=/tmp` and use the default
`wayland-0` display. No host socket, NIC or GPU is involved.

Add `C05_DISPLAY_INPUT=1` to allow nonblocking PL011 input from QEMU's
serial channel. The default still returns EOF. In this opt-in profile
read and read_nocancel on the input console return one raw byte or EAGAIN.
The descriptor must still refer to the console. An invalid destination
does not consume a byte. This is a polling interface without readiness
notifications, keyboard mapping or AppKit event generation.

One EL0 client connects to a separate K06 descriptor table. The harness
services the peer synchronously after network calls. It snapshots regular
files received via SCM_RIGHTS with pread and releases the references.
Finish writing before sending the descriptor. Later writes are invisible.
The display profile enables F01's display-pools feature. One file may
use all 4096 blocks (2 MiB). The compositor still caps each snapshot at
800 × 600 × 4 bytes. Other profiles keep the 512-block store. The display
arena reuses released storage within a fixed 16 MiB payload. First-fit
allocation rounds up to 128 bytes and uses a separate 512 KiB run table.
Fragmentation and exhaustion remain possible. Use only short, trusted tests.
X01 requests close after the first
mapped frame. At exit the serial log gives the mapping flag and FNV-1a
hash of the 800×600 BGRA output.

`tools/display.py` runs in check.sh. Its signed ARM64 wire client uses
the fixture libSystem and sends a 320×200 XRGB pattern in a 256000-byte
unlinked file. Both layouts must match an independent full-frame model
and receive buffer release, sync and close. A second case uses an
800×480 buffer at scale two for a 400×240 logical window. Its 1,536,000-byte
file contains packed rows. The output clips the rightmost 64 pixels because the
window starts at physical x=64. Omitting the final commit
must leave the background unchanged. This exercises the Wayland protocol
directly. Running a libwayland application is a separate check.

The one-frame C05 adapter in `fixtures/xrgb.c` takes a caller-owned
top-down XRGB8888 bitmap with explicit byte length, stride and scale.
It sends only visible row bytes. The client poisons source padding with
magenta and rejects invalid stride, short buffers, address wrap, invalid
scale and fractional logical dimensions before opening the socket.
Use it once per process. A protocol or transport error ends the test.
The display connection stays open for final readback.

With QEMU virt TCG and `-device ramfb`, the display profile also publishes
the final compositor frame at client exit. It uses V01's fw_cfg helpers,
EL1 identity-mapped RAM and the existing device mapping. Without ramfb
the serial check is unchanged. The display test starts a separate QEMU
instance paused, enables QMP and resumes it. After guest shutdown it
compares all 480,000 pixels from `screendump` with the wire client's
expected RGB output, including the background-only control at both slides.
This tests final scanout only. Interactive refresh, an AppKit backend and
Ghostty startup remain separate work.

### Optional workers in exec children

Build the child kernel with `C05_CHILD_WORKER=1 sh harness/build.sh "$out"`.
This selects the single-child profile and leaves F01 descriptors and
audited cross-task Mach delivery in place. Do not combine with C05_UNIX,
C05_DISPLAY or the standalone C05_WORKER. Only a committed exec image
can register pthread entry points (366), copy v2 dispatch offsets
(368 operation 0x400), open a workqueue and run a worker. The shell and
pre-exec child retain their original single-thread behavior.

Each exec starts with a fresh K01 process. A failed exec leaves the active
state intact. The F03 thread table, Mach rights, TLS, floating-point
state and receive deadlines move with the task. Both parked slots
rotate with their VFS and Mach spaces. Exit discards the outgoing threads
before the slot is reused. Main keeps its PID-based thread ID. Each secondary ID
combines a slot-specific PID namespace with the F03 generation.

An empty timed Mach receive retries the SVC after a runnable local peer
gets a turn. The absolute deadline follows the receiving thread. When
all runnable threads are receiving, the earliest deadline governs parking.
Each can retry after a task exchange. A child can start one custom-stack
pthread after starting its sole reusable workqueue worker. THREAD_RETURN
parks that worker and keeps its port and stack for reuse while the detached
pthread runs. A second detached pthread fails with ENOMEM. The standalone
worker profile retains its original two slots. Child kevent_qos, a second
workqueue worker and general pthread scheduling remain outside this test.

Run `python3 -I tools/child_worker.py "$C05_OUT"` after tools/run.py.
The signed S stream probe uses distinct offsets in each bank and across
replacement execs. It checks registration, conflicting and malformed
setup, an invalid guest pointer, workqueue open, reuse, thread identity
and a worker sending to its main thread during an empty receive. The
disabled build must return ENOSYS for 366, 367 and 368. The P probe runs
both exec peers through the three-task registry and dead-name sequence,
then reuses each worker with its original offsets. After THREAD_RETURN
each peer starts and terminates three successive custom-stack pthreads
with the listener's 0x090008ff flags, reactivating the workqueue while
the pthread is live. It checks distinct ports, thread IDs, TSD copyout
failure, slot exhaustion and reuse after termination. Each enabled probe
must exit 37 with zero EL1 traps on both slide sets. These are wire-level
controls. They do not establish AppKit or LSDMachListener startup.

An exec child with a live detached pthread can retire its main thread
through 361. The port must name the calling thread. A nonempty stack range
must span whole private launch pages from the guard to just below the
current SP page. The mapper removes those translations, retaining the
bank's backing storage until replacement. Main termination with an exit
semaphore, a malformed range or only an idle worker is unsupported.

The P probe verifies that the surviving manager sees a dead main port,
loses access to the retired stack and can wake the original worker. The
parent requires pipe evidence of work after retirement, EOF and a single
wait status. One child exits explicitly with 27, one ends its last
pthread with a parked worker, and one leaves a callback running. For
implicit exit the scheduler reports status zero only when no ordinary
thread or active callback remains. The normal child teardown then releases
IPC, descriptors and worker state before the parent resumes.

A detached waiter may defer a retry-safe operation via
`c05_defer_retry(&C05_FILES)` before changing the original SVC arguments
or PC. On acceptance return directly from the syscall handler. The
scheduler saves the blocked frame, retries after local peer progress,
or restores the waiter and returns 2 for a task handoff after Rust has
released all borrows. A suspended launcher or timed receiver can run.
With no eligible peer, the original caller gets EAGAIN. A provider that
consumed a changelist must maintain pending state across retries. This
protocol does not add kevent or workloop operations.

Two additional P cases park the detached manager on an empty blocking
pipe before main exits. The parent must observe a live child via WNOHANG.
One supplies input and the other blocks in wait4 without sending. Both
check the manager resumes with the appropriate result, can still use
the workqueue, and leaves one reaped status.

### Detached child signal wait

With C05_CHILD_WORKER=1, exec banks use K03 for per-thread masks.
Selector 329 takes a mode and two optional pointers to 32-bit masks.
Threads inherit their creator's mask. K03 removes SIGKILL and SIGSTOP.
A bad output pointer reports EFAULT after the mask change, matching
K03's checked-copy convention. Selector 410 accepts a scalar mask for
the detached pthread. See XNU xnu-12377.121.6 `bsd/kern/kern_sig.c`
lines 869–898 and 1151–1194.

The scheduler holds the full F03 thread ID and its saved frame. If no
local work remains, outcome 3 transfers the task to a stopped bank
without rewinding the PC or returning to EL0. This wait has no deadline.
Outcome 2 remains for retryable operations. A launcher with no other
runnable sender gets EAGAIN for a blocking wait4 on this child. The
signal waiter itself never gets EAGAIN or a synthetic EINTR. If there
is no process to hand off to, the harness stops with a diagnostic.

The only supported signal delivery here is SIGKILL from the launcher
to its stopped child by positive PID. The kernel checks the K03 waiter,
releases its bank resources and records a signal wait status. Caught
signals, handler frames, sigreturn and general kill are outside this
profile. The P fixture checks mask inheritance and isolation, bad inputs,
real workqueue Mach traffic before 361, WNOHANG after main retirement,
a separate Mach timeout and peer exit, then SIGKILL and one reap.

### Child kqueue and kevent_qos

Add `C05_CHILD_KQUEUE=1` to the child build to route syscalls 362 and 374 to
K04. F01 assigns the lowest free descriptor and owns all aliases. The
limit is eight distinct queues per process within the shared pool of
64 open descriptions. The final close releases the queue, including
when dup2 replaces its last descriptor. The initial flags are read/write
and close-on-exec. Process confinement excludes even aliases with
FD_CLOEXEC cleared from fork and exec. See XNU xnu-12377.121.6
`bsd/kern/kern_event.c` lines 3066–3070 and `bsd/kern/kern_descrip.c`
lines 1003–1007 for those interface rules.

The T and U cases in `tools/child_worker.py` cover creation, aliases,
exhaustion, close, reuse, fork, exec and exit on both slide sets. The
disabled control expects ENOSYS for both calls.

The child kevent_qos adapter resolves the caller's descriptor to its
F01 open description before entering K04. It supports EVFILT_USER and EVFILT_MACHPORT
with 64 registrations shared across the harness and up to 64 changes or
results per call. Aliases see the same pending events. The signed probes
exercise EV_ADD, NOTE_TRIGGER, EV_CLEAR, EV_ONESHOT, mixed changes,
error-only output, descriptor reuse across tasks and a worker switch.
Invalid or non-queue descriptors return EBADF. When both auxiliary
pointers are present, the capacity word must be readable and writable. USER consumes
none of it. See XNU xnu-12377.121.6 `bsd/kern/kern_event.c` lines
7355 and 7430–7468.

For a descriptor queue with C05_CHILD_WORKER=1, one outstanding call
per initialized exec scheduler can park using outcome 2. K04 resumes
the original waiter with the saved queue key and auxiliary capacity.
Local peer progress or a task switch can cause a readiness check. An
empty check leaves the waiter pending. Changelists are never replayed.
If no other process can run or the worker scheduler is absent, an enabled
Mach timer on this queue can wake the call within one second. EL1 waits
until its absolute deadline and K04 retries the saved call. Otherwise
the adapter returns EAGAIN, including when another retry owns the slot.
Workq queues and MEMORYSTATUS remain unsupported.

An ordinary Mach receive right can report readiness with zero fflags.
The data field identifies the receiving port. Direct receive accepts
LARGE, LARGE_IDENTITY and a format-0 AV trailer, with or without
STRICT_REPLY (0x0700020e or 0x0700000e). This profile has no voucher
rights or installed MAC labels. It extends the kernel audit trailer
to 68 bytes with the guarded receive context (zero by default), ALLOW and
no sender label. Nonzero xflags, ext buffers, other receive options and
send-only rights return ENOTSUP. Absent names return ENOENT. The usual
EV_ERROR reporting applies when an output slot is available. Port sets,
stack data and explicit receive buffers are outside this adapter.

The signed # case in `tools/child_worker.py` registers a checked-in
service and a notification-only port. A workqueue thread blocks with
16 event slots and a 32 KiB auxiliary buffer while the detached thread
sleeps in 410 and main exits via 361. A separate launcher sends an AX
check-in, receives a reply through the transferred right, then sends a
second message. Tests cover a non-repeatable deletion, sender PID and
sequence, short and invalid buffers, exact capacity, rearming, and one
ordinary receive after a readiness event. The worker then wakes on a
Mach timer while the parent waits in wait4. The parent checks timer
cancellation, readiness without consumption, and rollback of an auxiliary
receive before successful delivery in exactly 116 bytes. This is a guest wire test.
The full launchservicesd listener requires separate SDK replay.

The signed & case exercises three processes. Bank 1 waits in kevent_qos
on a readiness-only service registration. Bank 2 sends the 112-byte
MAKE_SEND check-in, writes a completion marker, closes the pipe and
waits on a guarded port set with a half-second timer. Both children must
detach before the launcher can finish fork, read the marker and EOF,
and send its 124-byte lookup. Otherwise the children can keep exchanging
frames until the server timer expires (status 201). The interpreter
and IPC spaces still switch through the existing park and resume hooks.

The listener drains via audited 16 KiB polls, rearming if the first poll
sequence runs dry. The launcher receives a 116-byte reply via 0x106
with a 4096-byte buffer and sends through the returned right. The server
checks actual receipt before exit. A negative control rejects a body
MOVE_RECEIVE descriptor. Only the bootstrap service check-in transfers
the listener receive right. The test covers transport and scheduling,
without running AppKit or answering AX queries.

The optional G case requires #831 4f75b160 spawn support. Overlay its
harness changes, retaining worker_image() with the timer-adjusted wake,
the !spawned guard on fork detachment, both pipe paths, the SIGKILL
waiter check before spawn signals, and kqueue dispatch before child_call.
Keep this branch's fixtures and runner. From runtime/start run
`C05_SPAWN=1 python3 -IB tools/child_worker.py "$OUT"` with an existing
C05 run directory. Only G enables syscall 244. Other cases retain their
original profiles, including the unsupported SIGTERM control.

G checks rollback on a missing executable, then spawns bank 2. After
the marker and EOF it allows 100 ms for lookup while the writer performs
200 ms of guest work before entering the set wait. On the first timed
receive the parent gives a second-slot deferred kevent one retry before
returning to a child stopped at close. A retry keeps the absolute deadline
and cannot repeat that preference. The spawn path uses exchange only,
without restoring a fork snapshot. The timing is a regression condition,
not a measurement of SDK startup latency.

Interface references are XNU xnu-12377.121.6
`osfmk/ipc/ipc_pset.c` (filt_machportattach and filt_machportprocess),
`osfmk/ipc/mach_msg.c` (mach_msg_receive_results),
`osfmk/ipc/ipc_kmsg.c` (strict reply with a voucher) and
`osfmk/mach/message.h` (arm64 trailer layout).

### Dispatch manager and callback worker

With `C05_CHILD_WORKER=1 C05_CHILD_KQUEUE=1`, add
`C05_CHILD_DISPATCH=1` for a second K01 workqueue worker per child.
The four F03 slots accommodate main, a detached pthread, the event
manager and a callback. A per-boot counter assigns secondary thread
IDs in the upper half of the 64-bit range so reuse of the retired main
slot cannot alias another secondary thread. The main ID stays unchanged.
The default profile still has a single worker.

Darling libdispatch 23f70bf5 uses a nonreturning manager loop in
`src/queue.c`. In `src/event/event_kevent.c`, an ordinary Mach receive
source sets pending data on readiness and schedules its target queue.
The manager can return to kevent without consuming the Mach message.
A work request queued behind that manager cannot rely on THREAD_RETURN.

Run `python3 -IB tools/child_worker.py "$OUT"` as above. H checks
the readiness-only event, then issues one thread request and reenters
374 with zero changes. A distinct worker checks its port, TSD, stack
and thread identity before polling the service and sending the reply.
Only after the reply does the callback trigger EVFILT_USER. The manager
must receive that event once and retain its original TSD, port and ID.
With the #831 overlay and `C05_SPAWN=1`, V also tests this path with
the spawned writer. In a #805 integration keep its live-worker check
under the single-worker guard and its pending-batch accounting.

With #805 and #831, run
`C05_TEST_PENDING=1 C05_SPAWN=1 python3 -IB tools/child_worker.py "$OUT"`.
The same signed H and V clients also run with one worker. Status 205
requires a Mach receive timeout and a still-live listener. Both profiles
must print the request marker exactly once after a successful 368.
Without #805 a busy worker can reject the request with ENOMEM, which
does not qualify as a queued request.

The SDK traced syscall 368 through the worker route on both layouts.
After readiness on 0x607, the manager requested one thread at priority
0x840008ff. The request succeeded and live/idle/pending went from
1/0/0 to 1/0/1 before the manager blocked again in 374.

The paired test starts at the first 0x840008ff request (x4 0x254004).
That worker requests the 0x02000000 manager and calls THREAD_RETURN.
With one worker it becomes the manager (0x264000). With two, a new
manager (0x244000) leaves the initial worker available to handle the
next 0x840008ff request (0x274004). Reuse checks the original thread ID,
port and pthread address. Live libdispatch delivery needs the SDK replay.
