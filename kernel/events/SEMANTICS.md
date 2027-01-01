# F07 semantics and trace format

This file is the contract for both implementations: the Rust hub (`src/events.rs`)
and the independent Python model (`tools/model.py`), which is written from this
file only. Both replay the traces in `vectors/*.trace`, and their outputs must be
byte-identical.

Each rule has a status:
- **public**: Darwin-visible behavior taken from public headers and man pages
  (kqueue(2), poll(2)).
- **choice**: a project choice where Darwin behavior is not yet observed on a
  Mac. A09 native capture will confirm or revise it (see README, Unknowns).
- **internal**: a kernel-internal convention. No program can observe it
  except through timing.

## 1. Public surface

| Call | Number | Status |
|---|---|---|
| `poll` | 230 | implemented |
| `kqueue` | 362 | implemented |
| `kevent` | 363 | implemented |
| `select` 93, `kevent64` 369, `kevent_qos` 374, `kevent_id` 375, `workq_open` 367, `workq_kernreturn` 368 | | ENOSYS, reported as unsupported |

Filters: `EVFILT_READ` (-1), `EVFILT_WRITE` (-2), `EVFILT_TIMER` (-7), and
`EVFILT_USER` (-10) are implemented. Known Darwin filters AIO -3, VNODE -4,
PROC -5, SIGNAL -6, MACHPORT -8, FS -9, VM -12 and EXCEPT -15 give ENOTSUP
(choice). Any other filter gives EINVAL (public).

Change flags accepted: ADD 0x1, DELETE 0x2, ENABLE 0x4, DISABLE 0x8, ONESHOT
0x10, CLEAR 0x20, RECEIPT 0x40 and DISPATCH 0x80. Any other bit, including
UDATA_SPECIFIC 0x100, gives ENOTSUP (choice).

## 2. Objects

- A **descriptor** is a number in the process table. It refers to an **open
  file**, which has an identity and readiness. For a pipe, the read end has
  `read = (data: bytes buffered, eof: write end closed)` and no write side.
  The write end has `write = (data: free space, eof: read end closed)` and no
  read side. A kqueue descriptor has neither side.
- A direction is **ready** when `data > 0 or eof`.
- A **knote** is keyed by (kqueue, ident, filter). It stores persistent flags
  (ONESHOT, CLEAR, RECEIPT, DISPATCH), udata, enabled, and whether it is
  **active** (queued). It has a queue position. For READ or WRITE it also
  stores the open file it was attached to.

## 3. kevent(kq, changes, nevents, timeout)

1. If `kq` is not a live kqueue descriptor, the call fails with EBADF (public).
2. Changes apply in order. For each change:
   a. Filter check (section 1). Flag check (section 1).
   b. `DELETE`: remove the knote. ENOENT if it does not exist (public). Done.
   c. READ or WRITE: `fflags != 0` gives ENOTSUP (choice). If ident is not an
      open descriptor, EBADF (public). If the descriptor lacks that direction,
      EINVAL (choice).
   d. If no knote exists: without `ADD`, ENOENT (public). With `ADD`, a TIMER
      change validates its period (below) first. If the knote table is full,
      ENOMEM. Otherwise a knote is created: enabled, not active, flags 0,
      udata 0, attached to the current open file.
   e. If a knote exists and the change has none of ADD, ENABLE or DISABLE,
      nothing happens (success), except for USER, which goes on with f–i
      (this is how a USER event is triggered: flags 0, fflags NOTE_TRIGGER).
   f. With `ADD`: persistent flags := change flags & (ONESHOT|CLEAR|RECEIPT|DISPATCH),
      udata := change udata. TIMER: set the period, deadline := now + period
      (or now if `data == 0`), expirations := 0, not active. An invalid period
      fails the change and leaves the knote unchanged. USER: apply the
      fflags operation (below).
      Without `ADD`, a USER change still applies its fflags operation.
   g. USER with NOTE_TRIGGER (0x01000000) in fflags: mark triggered.
   h. `DISABLE`: not enabled, not active. Otherwise `ENABLE`: enabled.
   i. If enabled, run the activation check: USER is active when triggered.
      TIMER: if `deadline <= now`, fire (section 5), then active when
      expirations > 0. READ or WRITE: active when the direction is ready now.
      Activating wakes this kqueue's waiters (section 7).
   j. On error, or whenever the change has `RECEIPT`: if an output slot is
      free, write `{ident, filter, flags: EV_ERROR (0x4000), fflags: 0, data:
      errno or 0, udata}` to it (public). On error with no free slot, the whole
      call fails with that errno. Earlier changes stay applied (public).
3. If any EV_ERROR entry was written, or `nevents == 0`, return the count of
   entries written. Do not collect and do not wait (choice, follows the BSD
   implementations).
4. Collect (section 4). If at least one event was collected, or the timeout is
   zero, return the count. Otherwise block (section 7) with deadline `now +
   timeout`, or no deadline if timeout is infinite. If all wait slots are in
   use, the call fails with ENOMEM (limit).

**USER fflags operation** (public): `v = fflags & 0x00ffffff`. By
`fflags & 0xc0000000`: FFNOP 0 keeps the saved value, FFAND 0x40000000 makes it
`saved & v`, FFOR 0x80000000 makes it `saved | v`, FFCOPY 0xc0000000 makes it
`v`.

**TIMER period**: `data < 0` gives EINVAL. Unit from fflags: none means ms,
SECONDS 0x1, USECONDS 0x2, NSECONDS 0x4. Two unit bits give EINVAL. Any other
fflags bit (ABSOLUTE 0x8, leeway, QoS) gives ENOTSUP (choice). period_ns :=
max(1, data × unit).

## 4. Collect (deliver from one kqueue, up to nevents)

Active knotes are delivered in queue order: the order in which they became
active (internal order, but observable, so it is fixed here as **choice**).
Activating a knote that is already active keeps its place. Only knotes that
were active when collect began are eligible. A knote re-queued during this
collect waits for the next one.

For each eligible knote, in order, until `nevents` events are written:
- READ or WRITE: if the descriptor's current open file is not the attached one,
  the knote is dropped (stale, counted, and an invariant failure, because the
  close hook should have removed it). If the direction is not ready, the knote
  becomes inactive and nothing is reported. Otherwise report `data` = the
  direction's data, and flags = persistent flags | EV_EOF (0x8000) if eof.
  After delivery, without CLEAR it stays active and moves to the back (level
  triggered). With CLEAR it becomes inactive.
- TIMER: report data = expirations since the last delivery, then reset them to
  0 and make the knote inactive.
- USER: report fflags = saved fflags. With CLEAR, triggered := false and
  saved fflags := 0, and the knote becomes inactive. Without CLEAR it stays
  active and moves to the back.
- Reported `fflags` is 0 except for USER. `udata` is the stored udata.
  Reported flags never include ADD, DELETE, ENABLE or DISABLE (choice).
- After delivery: ONESHOT removes the knote. DISPATCH makes it disabled and
  inactive (public).

## 5. Time

The clock is a monotonic value in ns. `advance(now)` runs at each clock
change, in this order:
1. Every enabled TIMER knote with `deadline <= now` fires, in order of
   deadline, ties by the order the knotes were created (choice): `n = (now -
   deadline) / period + 1`, expirations += n, deadline += n × period, and the
   knote is activated, waking its kqueue's waiters.
2. Every blocked wait with a deadline `<= now` is woken.

## 6. poll(fds, timeout)

- More than 8 entries (the model limit `P`) gives EINVAL (choice, limit).
- For each entry: `fd < 0` gives revents 0 and does not count. A closed
  descriptor gives POLLNVAL 0x20 and counts. Otherwise revents is built as
  follows. If the read side exists, `data > 0` adds `events & (POLLIN 0x1 |
  POLLRDNORM 0x40)`, and eof adds POLLHUP 0x10. If the write side exists,
  eof adds POLLHUP. Otherwise `data > 0` adds `events & (POLLOUT 0x4 |
  POLLWRNORM 0x4)`. POLLPRI and the band bits are never reported. An entry
  counts when revents != 0. (public mapping, with details as choice)
- If the count is > 0 or the timeout is 0, return the count. Otherwise block
  with the deadline (ENOMEM if no wait slot is free).

## 7. Waits, wakes and resume (internal, except where noted)

- A blocked call is a **wait** with a block order (FIFO sequence), a deadline
  or none, and either (kevent, kqueue, nevents) or (poll, fd list).
- **Wakes**: a wake is a hint that the wait may be able to finish.
  - kevent waits on kqueue Q are woken when a knote of Q is activated (section
    3.2.i, section 5, and section 8 readiness changes), and when Q is closed.
  - poll waits are woken on any readiness change or close of a descriptor in
    their list.
  - Any wait is woken by its deadline (section 5).
  - Several waits woken by one operation wake **in block order** (FIFO).
    Every matching wait is woken. This is a wake-all, so no wake is lost when
    one waiter is canceled (internal).
- **resume** of a wait: if its kqueue was closed while it was blocked, the call
  fails with EBADF (choice) and the wait ends. Otherwise it collects (kevent)
  or rescans (poll). If the count is > 0, return it. If the deadline has
  passed, return 0 (timeout). Events win over a simultaneous timeout (choice).
  Otherwise the wait stays blocked (a **rewait**, counted, and the basis of the
  no-busy-loop evidence).
- **cancel** of a wait (thread canceled or torn down) forgets it. It is never
  woken again.

## 8. Descriptors (the F01 close hook)

- **close(fd)**: every READ or WRITE knote with ident fd, in every kqueue, is
  removed, together with its queued events (public). If fd is a kqueue, the
  kqueue and all its knotes are destroyed and its waiters are woken (resume
  gives EBADF). poll waits whose list holds fd are woken. On rescan they see
  POLLNVAL (choice).
- A descriptor number reused by a new open file starts with no knotes (public).
- **Readiness change of fd**: every enabled READ or WRITE knote on fd whose
  direction is now ready is activated (waking its kqueue's waiters). poll
  waits on fd are woken.
- **Regular files** (F01 `kernel/vfs`, through `src/fdlayer.rs`): READ data is
  the file size minus this descriptor's offset, and the file is ready while
  that is > 0 (public); a write through any descriptor on the file is a
  readiness change for every descriptor on it (public). WRITE data is the room
  left before F01's 32 KiB per-file limit (choice). poll uses the same levels,
  so a file at its end has no POLLIN (choice; xnu may report regular files as
  always readable to poll).
- **Identity**: an open file is F01's open file description plus a generation
  the layer bumps when the last descriptor on it closes (internal). A
  description F01 reuses never matches an old knote, even if the close hook
  was missed.

## 9. Trace format (`vectors/*.trace`)

Input is one operation per line. `#` starts a comment, and blank lines are
ignored. The runner's descriptors are F01's (`kernel/vfs`): 0–2 are F01's
console streams, and new descriptors take F01's lowest free number ≥ 3, up to
15 inclusive (EMFILE beyond). Pipe capacity is
64 bytes. Limits: 4 kqueues, 16 knotes, 4 waits, 8 poll entries. The clock
starts at 0 ms.

Each operation echoes nothing itself. It prints exactly the output lines
below, and then, if it caused wakes, one line `wake <name> <name>...` listing
every distinct woken wait **in block order**.

| Input | Effect | Output |
|---|---|---|
| `pipe` | new pipe: read end, then write end. Fewer than two free descriptors: `pipe err EMFILE`. | `pipe <r> <w>` |
| `write <fd> <n>` | If fd is not a pipe write end: `write <fd> err EBADF`. If the read end is closed: `write <fd> err EPIPE`. Otherwise accept `min(n, space)` bytes, then readiness change of the read end. | `write <fd> <accepted>` |
| `read <fd> <n>` | If fd is not a pipe read end: EBADF. Otherwise take `min(n, buffered)` bytes, then readiness change of the write end (if open). | `read <fd> <taken>` |
| `close <fd>` | If fd is not open: `close <fd> err EBADF`. Otherwise release it, run the close hook (section 8), then a readiness change of the peer end if it is a pipe end and the peer is open. | `close <fd> ok` |
| `kqueue` | new kqueue descriptor. No free descriptor, or the kqueue limit reached: `kqueue err EMFILE`. | `kqueue <fd>` |
| `kevent <name> <kq> <nevents> <timeout> [change...]` | section 3. Timeout is `inf` or a number of ms. | result (below) |
| `poll <name> <timeout> [fd:events...]` | section 6 | result |
| `resume <name>` | section 7 | result, or `resume <name> err ENOWAIT` if the name is not blocked |
| `cancel <name>` | section 7 | `cancel <name> live` or `cancel <name> dead` |
| `clock <ms>` | set the clock to that absolute time (never backwards), then advance | nothing |
| `check` | invariants | `check ok kqueues=<n> knotes=<n> waits=<n>`, or `check fail` followed by free text (implementations may word it differently; vectors never expect it) |

A **change** is `filter,ident,flags,fflags,data,udata`:
- filter: `read`, `write`, `timer`, `user`, `proc`, `vnode`, or a decimal integer.
- flags: `0` or `|`-joined names from `add`, `delete`, `enable`, `disable`, `oneshot`, `clear`, `receipt`,
  `dispatch`, `udata_specific`.
- fflags: `0`, or `|`-joined from `trigger`, `ffand`, `ffor`, `ffcopy`, `seconds`, `useconds`, `nseconds`,
  `absolute`, and hex numbers `0x..`.
- ident, data and udata are decimal (data may be negative).

**Result** of kevent, poll and resume, with `<op>` being `kevent` or `poll` as
the wait was created:
- finished: `<op> <name> = <n>`, then for kevent one line per returned event,
  `  ev <ident> <filter> <flags> <fflags> <data> <udata>`, and for poll one
  line per entry, `  pfd <fd> <revents>`.
- blocked: `<op> <name> blocked`. The name stays blocked until a resume
  finishes it, or until cancel.
- failed: `<op> <name> err <ERRNO>` (symbolic: ENOENT, EBADF, EINVAL, ENOMEM,
  ENOTSUP, EMFILE).

Printing rules:
- filter: `read`, `write`, `timer`, `user`, or decimal.
- flags: names joined with `|` in the order `oneshot clear receipt dispatch
  error eof`, or `0`.
- fflags: lower-case hex with `0x` prefix (`0x0` for zero).
- revents: names joined with `|` in the order `in rdnorm out hup nval`
  (`out` stands for 0x4, which is also POLLWRNORM), or `0`.
- The poll `events` input uses the same names, `|`-joined, or `0`.

A blocked name being reused by a new `kevent` or `poll` is a trace error; the
traces never do it.
