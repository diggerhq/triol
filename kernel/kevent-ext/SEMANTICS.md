# K04 semantics and trace format

The contract for both implementations: the Rust engine (`src/engine.rs`) and
the independent Python model (`tools/model.py`), which is written from this
file only. Both replay `vectors/*.trace`; their outputs must be
byte-identical.

Each rule has a status:
- **public**: Darwin-visible behavior from public headers and man pages
  (kqueue(2)/kevent(2), `sys/event.h` constants, `mach/message.h`).
- **choice**: a project choice where Darwin behavior is not yet observed on a
  Mac (A09 native capture confirms or revises it).
- **internal**: a kernel convention no program observes except by timing.

K04 is the kqueue surface libdispatch uses: `kevent64`, `kevent_qos`,
`kevent_id`, EVFILT_MACHPORT, EVFILT_TIMER with leeway and Mach time, the
workqueue kqueue and workloops. F07 (`kernel/events`) keeps `kqueue`,
`kevent` and `poll`. A kqueue descriptor is registered with both; F07's
`kevent` and K04's calls see separate knote sets on it (choice: libdispatch
uses only K04's calls on its kqueues).

## 1. Calls

| Call | Number | Arguments |
|---|---|---|
| `kevent64` | 369 | kq, changelist, nchanges, eventlist, nevents, flags, timeout (`struct timespec *`, NULL = forever) |
| `kevent_qos` | 374 | kq, changelist, nchanges, eventlist, nevents, data_out, data_available, flags |
| `kevent_id` | 375 | id, changelist, nchanges, eventlist, nevents, data_out, data_available, flags |

Layouts (public, little-endian, no padding beyond what is listed):
- `struct kevent64_s`, 48 bytes: ident u64 @0, filter i16 @8, flags u16 @10,
  fflags u32 @12, data i64 @16, udata u64 @24, ext[2] u64 @32.
- `struct kevent_qos_s`, 72 bytes: ident u64 @0, filter i16 @8, flags u16 @10,
  qos i32 @12, udata u64 @16, fflags u32 @24, xflags u32 @28, data i64 @32,
  ext[4] u64 @40.

Call flags (`KEVENT_FLAG_*`, public values): IMMEDIATE 0x1, ERROR_EVENTS 0x2,
WORKQ 0x20, WORKLOOP 0x400, DYNAMIC_KQ_MUST_EXIST 0x4000,
DYNAMIC_KQ_MUST_NOT_EXIST 0x8000. Any other bit (STACK_DATA 0x4,
PARKING 0x800, the servicer bits, ...) fails the call with ENOTSUP and is
recorded as unsupported `kevent_flag` (choice).

Target kqueue (choice where not stated):
- `kevent64` and `kevent_qos` without WORKQ: `kq` must be a kqueue
  descriptor registered with K04, else EBADF (public). WORKLOOP or the
  DYNAMIC bits here: EINVAL.
- `kevent_qos` with WORKQ: `kq` must be -1, else EINVAL. The target is the
  process's one **workq kqueue**, created on first use (ENOMEM if the kqueue
  table is full). WORKQ with WORKLOOP or the DYNAMIC bits: EINVAL.
- `kevent64` with WORKQ: EINVAL.
- `kevent_id` requires WORKLOOP and not WORKQ, else EINVAL. `id == 0`:
  EINVAL. Both DYNAMIC bits: EINVAL. The target is the **workloop** with that
  id. MUST_EXIST and no such workloop: ENOENT. MUST_NOT_EXIST and it exists:
  EEXIST (public). Otherwise a missing workloop is created (ENOMEM if the
  kqueue table is full).
- Limits are checked first: `nchanges` or `nevents` above 64 gives EINVAL
  (limit; traces use fewer).

Timeout: `kevent64` waits until its timeout (NULL = forever); IMMEDIATE
makes it 0. `kevent_qos` on a descriptor waits forever unless IMMEDIATE. On
the workq kqueue or a workloop a call never waits: it behaves as IMMEDIATE
(choice; their events go to thread requests, section 6).

`data_out`/`data_available` are ignored (STACK_DATA is unsupported).

## 2. Filters and change flags

Implemented: READ -1, WRITE -2, TIMER -7, MACHPORT -8, USER -10. Known but
unimplemented: AIO -3, VNODE -4, PROC -5, SIGNAL -6, FS -9, VM -12,
EXCEPT -15, WORKLOOP -17: ENOTSUP, recorded as unsupported
`kevent_filter_<n>` where n is the absolute value (choice). Any other filter:
EINVAL (public).

Change flags accepted: ADD 0x1, DELETE 0x2, ENABLE 0x4, DISABLE 0x8,
ONESHOT 0x10, CLEAR 0x20, RECEIPT 0x40, DISPATCH 0x80, UDATA_SPECIFIC
0x100, VANISHED 0x200. Any other bit gives ENOTSUP (choice). VANISHED
without UDATA_SPECIFIC gives EINVAL (choice).

`qos` and `xflags` of a change are stored/ignored: qos is kept on the knote
and reported back; it never reorders delivery (choice: one vCPU).

## 3. Knotes

A knote belongs to one kqueue (descriptor kqueue, workq kqueue or workloop).
Its key is (kqueue, ident, filter, specific) where specific is the udata when
the knote was created with UDATA_SPECIFIC and "none" otherwise (public: this
is what UDATA_SPECIFIC means). A change matches the knote whose key has the
change's kqueue, ident and filter, and specific = the change's udata if the
change has UDATA_SPECIFIC, else none. So one (ident, filter) can have one
plain knote and any number of udata-specific ones.

A knote stores: persistent flags (ONESHOT, CLEAR, RECEIPT, DISPATCH,
UDATA_SPECIFIC, VANISHED), udata, qos, enabled, active (queued with a queue
position), plus per filter: the open file (READ/WRITE); period, deadline,
armed, absolute and pending expirations (TIMER); saved fflags and triggered
(USER); receive options, buffer address ext[0] and size ext[1], vanished
(MACHPORT).

## 4. Applying changes

Changes apply in order. For each change:

a. Filter check, then flag check (section 2).
b. DELETE: remove the matching knote (and its queued event); ENOENT if none
   (public). Done.
c. Source check, on every change that is not a DELETE:
   - READ/WRITE: fflags != 0 gives ENOTSUP (choice). ident not an open
     descriptor: EBADF (public). Descriptor lacks that direction: EINVAL.
   - MACHPORT: fflags bits outside MACH_RCV_MSG 0x2, MACH_RCV_LARGE 0x4,
     MACH_RCV_VOUCHER 0x800 and the trailer bits 0xff000000 give ENOTSUP
     (choice). MACH_RCV_MSG with ext[0] == 0 (the stack-data receive) gives
     ENOTSUP, recorded as unsupported `kevent_rcv_stack` (choice). ident
     above 0xffffffff or not a receive right of this task: EINVAL (choice).
   - TIMER: the spec (below) is validated only when the change has ADD.
d. No matching knote: without ADD, ENOENT (public). With ADD the TIMER spec
   is validated, then ENOMEM if the knote table is full. A new knote is
   enabled, inactive, flags 0, udata 0, qos 0, attached to the descriptor's
   current open file (READ/WRITE).
e. An existing knote and none of ADD, ENABLE, DISABLE: nothing (success),
   except USER, which goes on with f–i.
f. ADD: persistent flags := change flags & (ONESHOT|CLEAR|RECEIPT|DISPATCH|
   UDATA_SPECIFIC|VANISHED); udata := change udata; qos := change qos.
   TIMER: arm (below); expirations := 0; inactive. USER: fflags operation
   (as F07: FFNOP/FFAND/FFOR/FFCOPY on the low 24 bits). MACHPORT: receive
   options := fflags, buffer := ext[0], size := ext[1].
   Without ADD, USER still applies its fflags operation.
g. USER with NOTE_TRIGGER 0x01000000: triggered.
h. DISABLE: disabled and inactive. Otherwise ENABLE: enabled.
i. If enabled, activation check: USER when triggered; TIMER: if armed and
   deadline <= now it fires (section 7), then active when expirations > 0;
   READ/WRITE when the direction is ready; MACHPORT when vanished or at least
   one message is queued on the port. Activation: section 6.
j. On error, or with RECEIPT: if an output slot is free, write
   `{ident, filter, flags: EV_ERROR 0x4000, fflags 0, data: errno or 0, udata,
   qos 0, ext all 0}` (public). On error with no free slot the call fails with
   that errno; earlier changes stay applied (public).

Then: if any EV_ERROR entry was written, or nevents == 0, or ERROR_EVENTS is
set, return the count written, without collecting or waiting (public for
ERROR_EVENTS; choice otherwise, as F07). Otherwise collect (section 5). If
something was collected or the effective timeout is 0, return the count.
Otherwise block (section 8; ENOMEM if no wait slot is free).

**TIMER spec**: `data < 0`: EINVAL. fflags may hold at most one unit:
SECONDS 0x1, USECONDS 0x2, NSECONDS 0x4, MACHTIME 0x100 (two or more:
EINVAL); none means milliseconds. Also allowed: ABSOLUTE 0x8, LEEWAY 0x10,
CRITICAL 0x20, BACKGROUND 0x40, MACH_CONTINUOUS_TIME 0x80. Any other bit
gives ENOTSUP (choice). `v = data × unit` in ns, saturating; MACHTIME units
are ticks, `ns = floor(ticks × numer / denom)` with the timebase (traces:
numer 125, denom 3) computed without overflow, saturating at 2^64-1.
- relative (no ABSOLUTE): period := max(1, v); deadline := now + v
  (saturating); periodic.
- ABSOLUTE: deadline := v on the monotonic clock; not periodic (fires once,
  then disarmed until the next ADD). The kernel has one clock, so the wall
  clock, absolute and continuous Mach time all read it (choice; the guest
  never sleeps).
- LEEWAY (leeway in ext[1]), CRITICAL and BACKGROUND are accepted and do not
  change when the timer fires: it fires at its deadline, which satisfies any
  leeway (public: leeway only permits lateness).

## 5. Collect

As F07: active knotes in activation order (FIFO queue position; activating
an already active knote keeps its place). Only knotes active when the
collect began are eligible, up to nevents. Per knote:

- READ/WRITE: the descriptor's current open file is not the attached one:
  drop the knote (stale, counted, invariant failure). Direction not ready:
  inactive, nothing reported. Else data = level data, flags |= EOF 0x8000 on
  eof. Without CLEAR: stays active, moves to the back. CLEAR: inactive.
- TIMER: data = expirations, then expirations := 0, inactive.
- USER: fflags = saved fflags. CLEAR: triggered := false, saved := 0,
  inactive. Without CLEAR: stays active, moves to the back.
- MACHPORT:
  - vanished: report flags | VANISHED 0x200 | EOF, data 0, then remove the
    knote (choice).
  - no queued message: inactive, nothing reported.
  - without MACH_RCV_MSG: data = number of queued messages (choice).
  - with MACH_RCV_MSG: the kernel receives the first message into the
    buffer (size ext[1], MACH_RCV_LARGE honoured as mach_msg does). Report
    fflags = the mach_msg return code (0 = MACH_MSG_SUCCESS, 0x10004004 =
    MACH_RCV_TOO_LARGE), data 0, ext[0] = buffer, ext[1] = received size (or
    required size when too large) (choice for data/ext use).
  - then without CLEAR: stays active, moves to the back (the next collect
    rechecks the queue). CLEAR: inactive.
- Reported: ident, filter, flags = persistent flags & (ONESHOT|CLEAR|RECEIPT|
  DISPATCH|UDATA_SPECIFIC) plus EOF/VANISHED as above, fflags 0 except USER
  and MACHPORT receive, udata, qos = the knote's qos, ext 0 except MACHPORT
  receive. `kevent64` output carries ext[0], ext[1] and drops qos.
- After delivery: ONESHOT removes the knote; DISPATCH makes it disabled and
  inactive (public).

## 6. Activation, waits and thread requests

Activating a knote of kqueue Q queues it (if not already) and then:
- Q is a descriptor kqueue: every kevent64/kevent_qos wait on Q is woken
  (wake-all, in block order, internal).
- Q is the workq kqueue or a workloop: if Q has no outstanding thread
  request, one is posted (`request`): the kernel will run a workqueue thread
  that services Q (internal mechanism, observable as the upcall; choice for
  one request at a time).

A call that collects from the workq kqueue or a workloop (nevents > 0, no
EV_ERROR entry, not ERROR_EVENTS) is its servicer: before collecting it
clears Q's outstanding request; after collecting, if Q still has an active
knote, a new request is posted. **service(Q)** (the upcall path: a woken
workqueue thread asks for Q's events) does the same without changes.

A workloop is destroyed at the end of a `kevent_id` call that resolved it
(including one that then fails, e.g. EEXIST), or after a service, when it
has no knotes and no outstanding request (choice). Hooks (section 9) that
empty a workloop do not destroy it.

## 7. Time

Monotonic clock in ns. `advance(now)`:
1. Every enabled, armed TIMER knote with deadline <= now fires, in order of
   deadline, ties by creation order (choice). Periodic: `n = (now -
   deadline) / period + 1`, expirations += n, deadline += n × period.
   Absolute: expirations := 1, disarmed. The knote is activated (section 6).
2. Every blocked wait with a deadline <= now is woken.

Applying a change (section 4i) fires a due timer the same way.

## 8. Waits, resume, cancel (internal unless noted)

As F07: a blocked call is a wait with block order, deadline (or none) and
(kqueue, nevents). resume: kqueue closed while blocked gives EBADF (choice).
Otherwise collect; count > 0 returns it; deadline passed returns 0 (events
win over a simultaneous timeout, choice); else rewait (counted). cancel
forgets the wait.

## 9. Hooks from descriptors and ports

Hooks that activate several knotes do so in knote creation order (choice;
this fixes delivery order within a kqueue and the order of `request` lines).

- **fd_closed(fd)**: every READ/WRITE knote with ident fd, in every kqueue,
  is removed (public). If fd is a K04 kqueue it is destroyed with its knotes
  and its waiters are woken (resume gives EBADF).
- **fd_changed(fd)**: enabled READ/WRITE knotes on fd whose direction is
  ready are activated.
- **port_changed(name)**: the number of queued messages on the port changed.
  Enabled MACHPORT knotes on name with at least one message queued are
  activated. This is the wakeup the negative control drops.
- **port_gone(name)**: the receive right died. MACHPORT knotes on name with
  VANISHED become vanished and, if enabled, are activated; the others are
  removed (choice).

## 10. Trace format (`vectors/*.trace`)

One operation per line; `#` comments and blank lines ignored. Descriptors
come from F01 via F07's descriptor layer: 0–2 are console, new descriptors
take the lowest free number ≥ 3 up to 15 (EMFILE beyond). Pipe capacity 64
bytes. Ports are a test fake: names are 0x103, 0x203, 0x303, ... (the n-th
created port is `n*0x100+3`, printed in decimal), each queue holds at most 4
messages; a message is just a size in bytes. Limits: 6 kqueues (descriptor,
workq and workloops together), 16 knotes, 4 waits. Clock starts at 0 ms.
Timebase 125/3.

Output per operation, then, if it caused any, one line `wake <name>...`
listing every woken wait in block order, then one line per posted thread
request `request <q>` in posting order (`<q>` is `wq` or `wl:<id>`), then one
line per unsupported record `unsupported <what>`. (Within one operation:
first the operation's own lines, then `wake`, then `request`s, then
`unsupported`s.)

| Input | Effect | Output |
|---|---|---|
| `pipe` | as F07 | `pipe <r> <w>` or `pipe err EMFILE` |
| `write <fd> <n>` | as F07, then fd_changed(read end) | `write <fd> <n>` / `err EBADF` / `err EPIPE` |
| `read <fd> <n>` | as F07, then fd_changed(write end) if open | `read <fd> <n>` / `err EBADF` |
| `close <fd>` | as F07: fd_closed(fd), then fd_changed(peer) if a pipe end with an open peer | `close <fd> ok` / `err EBADF` |
| `kqueue` | new descriptor registered as a K04 kqueue (EMFILE when no descriptor or the kqueue table is full) | `kqueue <fd>` / `kqueue err EMFILE` |
| `port` | new receive right (at most 4 live, else `port err ENOMEM`) | `port <name>` |
| `send <name> <size>` | enqueue; `send <name> err EINVAL` if no such port, `err ENOSPC` when its queue is full; then port_changed | `send <name> ok` |
| `recv <name>` | a plain mach_msg receive by the program: dequeue the first message; then port_changed | `recv <name> <size>` / `recv <name> empty` / `recv <name> err EINVAL` |
| `destroy <name>` | the receive right dies: drop it and its messages, then port_gone | `destroy <name> ok` / `err EINVAL` |
| `kevent <call> <name> <target> <nevents> <timeout> <kflags> [change...]` | sections 1, 4 | result |
| `service <q>` | section 6, nevents 8; a missing workq kqueue or workloop gives `service <q> err ENOENT` | result, with `<op>` `service` |
| `resume <name>` / `cancel <name>` | section 8 | as F07 (`err ENOWAIT`, `live`/`dead`) |
| `clock <ms>` | set the clock (never backwards), then advance | nothing |
| `check` | invariants | `check ok kqueues=<n> knotes=<n> waits=<n>` |

`<call>` is `64`, `qos` or `id`. `<target>` is a descriptor number (64, qos),
`-1` (qos with WORKQ) or a decimal id (id). `<timeout>` is `inf` or a number
of ms for 64; `-` for qos and id. `<kflags>` is `0` or `|`-joined
`immediate`, `error_events`, `workq`, `workloop`, `must_exist`,
`must_not_exist`, and hex `0x..`. `<q>` for service is `wq` or `wl:<id>`.

A **change** is `filter,ident,flags,fflags,data,udata[,qos[,ext0[,ext1]]]`:
filter `read write timer machport user proc workloop` or decimal; flags `0` or
`|`-joined `add delete enable disable oneshot clear receipt dispatch
udata_specific vanished` or hex; fflags `0` or `|`-joined `trigger ffand ffor
ffcopy seconds useconds nseconds absolute leeway critical background
continuous machtime rcv_msg rcv_large` or hex; the rest decimal (data, qos
may be negative). Missing qos/ext are 0. `kevent64_s` has no qos field, so
for call `64` the qos column is ignored (the change's qos is 0). Machport ident is the port name in
decimal. The fake's receive: size = message size + 8 (trailer); fits when
size <= ext1; too large without RCV_LARGE destroys the message, with
RCV_LARGE keeps it (both report the required size).

**Result**, `<op>` = `kevent` (or `service`):
- finished: `<op> <name> = <n>` then one line per event:
  `  ev <ident> <filter> <flags> <fflags> <data> <udata> <qos> <ext0> <ext1>`
  (for `64`, qos prints as 0).
- blocked: `<op> <name> blocked`.
- failed: `<op> <name> err <ERRNO>` (ENOENT EBADF EINVAL ENOMEM ENOTSUP
  EMFILE EEXIST).

For `service`, `<name>` is the `<q>` text. Filters print as `read write
timer machport user` or decimal. Flags print `|`-joined in the order
`oneshot clear receipt dispatch udata_specific vanished error eof`, or `0`.
fflags print as lower-case hex `0x..`.
