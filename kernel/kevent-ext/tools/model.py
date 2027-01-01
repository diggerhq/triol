#!/usr/bin/env python3
"""Independent reference model of K04 (kevent64, kevent_qos, kevent_id,
EVFILT_MACHPORT, Mach-time timers, the workq kqueue and workloops).

Written from kernel/kevent-ext/SEMANTICS.md only (plus F07's SEMANTICS.md and
F07's independent Python model for the pipe/descriptor layer), without reading
the K04 Rust implementation or its tests. It replays one `vectors/*.trace`
file and prints the output defined in SEMANTICS.md section 10.

Usage:
    python3 -I tools/model.py FILE.trace [FILE.trace ...]

With several files, each file's output is preceded by `== <basename>` and
every file starts from a fresh state. A malformed trace stops the run with a
message on stderr and exit status 2. Standard library only.

AMBIGUITIES (the spec is silent or unclear; this model takes the most literal
reading, marked "MODEL CHOICE" in the code):

 A1  Call-level check order. Limits (>64), then unsupported kflag bits
     (ENOTSUP), then the per-call target rules in the order the spec lists
     them. For kevent64/kevent_qos on a descriptor, the flag EINVALs
     (WORKQ on 64, WORKLOOP/DYNAMIC) are checked before EBADF.
 A2  kevent64 changes have no qos field (struct kevent64_s), so a `64` change's
     qos column is ignored and the knote's qos becomes 0 on ADD.
 A3  The workq kqueue is created by any call that passes the WORKQ target
     checks, even if nothing else happens (nevents 0, no changes, a failing
     change). It is never destroyed.
 A4  "Activating ... posts a request if none is outstanding" and "wakes every
     wait" are applied on every activation, including re-activation of a
     knote that is already active (e.g. a second `send`, an ENABLE on an
     active knote, a `recv` leaving messages queued).
 A5  A servicing call on the workq kqueue / a workloop whose own changes
     activated a knote prints `request` twice: once when the change activates
     (no request outstanding), and again after the collect if a knote is
     still active (the servicer cleared the first one before collecting).
 A6  Workloop destroy check runs at the end of every kevent_id call that
     resolved an existing or created workloop, whether the call succeeded or
     failed (including EEXIST from MUST_NOT_EXIST on an empty workloop left
     behind by fd_closed/port_gone, which is then destroyed).
 A7  A kernel receive done by collect (MACH_RCV_MSG, including the
     too-large-destroy case) does not run port_changed; only the trace
     operations send/recv/destroy run the port hooks.
 A8  A vanished MACHPORT knote fails every non-DELETE change with EINVAL
     (the source check says the ident is no longer a receive right), so a
     disabled vanished knote can only be deleted, never re-enabled.
 A9  Hooks that activate several knotes (fd_changed, port_changed,
     port_gone) and the timer tie-break use knote creation order; this fixes
     both the FIFO queue order within a kqueue and the order of `request`
     lines across kqueues.
 A10 `service` output uses the kevent_qos layout (qos printed, ext printed).
 A11 `check kqueues=<n>` counts every live kqueue: descriptor, workq and
     workloops (the same table the 6-kqueue limit counts).
 A12 A failed `port` does not consume a name index (the n-th *created* port).
 A13 A `clock` value below the current clock is treated as a malformed trace.
 A14 MACHPORT collect with MACH_RCV_MSG ignores the trailer-request bits
     (0xff000000): the fake's received size is always message + 8.
 A15 EV_ERROR entries (error or receipt) use the change's ident, filter and
     udata; qos and ext are 0; for a `64` call qos prints 0 anyway.
 A16 Vanished report: fflags 0, data 0, ext 0 (not a receive); the knote is
     removed, so ONESHOT/DISPATCH after it have nothing to do.
 A17 Unsupported records are emitted every time the failing check runs, also
     when the error is written into an EV_ERROR slot or the call fails.
 A18 A change's MACH_RCV_MSG/ext0 == 0 check applies to every non-DELETE
     change (including ENABLE/DISABLE-only ones) using the change's own
     fflags/ext0, not the knote's stored options.
 A19 Timer check order: data < 0 (EINVAL), then two or more units (EINVAL),
     then unknown bits (ENOTSUP). The timer spec is checked before the
     knote-table ENOMEM for a new knote and before any update of an existing
     one (an invalid spec leaves the knote unchanged).
 A21 Descriptors 0-2 are open console streams with no read/write side: a
     READ/WRITE knote on them gives EINVAL (not EBADF), `close 0..2` succeeds
     (the numbers are then free but new descriptors still start at 3), and
     `read`/`write` on them give EBADF (not pipe ends).
 A20 Negative ident/udata/ext/id or nevents in a trace are malformed (they are
     unsigned in the ABI); `data` and `qos` may be negative.
"""

import os
import sys

# ---------------------------------------------------------------------------
# Constants

EVFILT_READ = -1
EVFILT_WRITE = -2
EVFILT_TIMER = -7
EVFILT_MACHPORT = -8
EVFILT_USER = -10
IMPLEMENTED_FILTERS = (EVFILT_READ, EVFILT_WRITE, EVFILT_TIMER, EVFILT_MACHPORT,
                       EVFILT_USER)
KNOWN_UNSUPPORTED_FILTERS = (-3, -4, -5, -6, -9, -12, -15, -17)
RW = (EVFILT_READ, EVFILT_WRITE)

EV_ADD = 0x1
EV_DELETE = 0x2
EV_ENABLE = 0x4
EV_DISABLE = 0x8
EV_ONESHOT = 0x10
EV_CLEAR = 0x20
EV_RECEIPT = 0x40
EV_DISPATCH = 0x80
EV_UDATA_SPECIFIC = 0x100
EV_VANISHED = 0x200
EV_ERROR = 0x4000
EV_EOF = 0x8000
ACCEPTED_CHANGE_FLAGS = 0x3FF
PERSISTENT_FLAGS = (EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH
                    | EV_UDATA_SPECIFIC | EV_VANISHED)
REPORTED_FLAGS = EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH | EV_UDATA_SPECIFIC

KEVENT_FLAG_IMMEDIATE = 0x1
KEVENT_FLAG_ERROR_EVENTS = 0x2
KEVENT_FLAG_WORKQ = 0x20
KEVENT_FLAG_WORKLOOP = 0x400
KEVENT_FLAG_MUST_EXIST = 0x4000
KEVENT_FLAG_MUST_NOT_EXIST = 0x8000
KEVENT_FLAG_DYNAMIC = KEVENT_FLAG_MUST_EXIST | KEVENT_FLAG_MUST_NOT_EXIST
SUPPORTED_KFLAGS = (KEVENT_FLAG_IMMEDIATE | KEVENT_FLAG_ERROR_EVENTS
                    | KEVENT_FLAG_WORKQ | KEVENT_FLAG_WORKLOOP
                    | KEVENT_FLAG_DYNAMIC)

NOTE_TRIGGER = 0x01000000
NOTE_FFLAGSMASK = 0x00FFFFFF
NOTE_FFCTRLMASK = 0xC0000000
NOTE_FFAND = 0x40000000
NOTE_FFOR = 0x80000000
NOTE_FFCOPY = 0xC0000000

NOTE_SECONDS = 0x1
NOTE_USECONDS = 0x2
NOTE_NSECONDS = 0x4
NOTE_ABSOLUTE = 0x8
NOTE_LEEWAY = 0x10
NOTE_CRITICAL = 0x20
NOTE_BACKGROUND = 0x40
NOTE_MACH_CONTINUOUS_TIME = 0x80
NOTE_MACHTIME = 0x100
TIMER_UNITS = NOTE_SECONDS | NOTE_USECONDS | NOTE_NSECONDS | NOTE_MACHTIME
TIMER_ALLOWED = (TIMER_UNITS | NOTE_ABSOLUTE | NOTE_LEEWAY | NOTE_CRITICAL
                 | NOTE_BACKGROUND | NOTE_MACH_CONTINUOUS_TIME)
TIMEBASE_NUMER = 125
TIMEBASE_DENOM = 3

MACH_RCV_MSG = 0x2
MACH_RCV_LARGE = 0x4
MACH_RCV_VOUCHER = 0x800
MACH_RCV_TRAILER_MASK = 0xFF000000
MACHPORT_ALLOWED = MACH_RCV_MSG | MACH_RCV_LARGE | MACH_RCV_VOUCHER | MACH_RCV_TRAILER_MASK
MACH_MSG_SUCCESS = 0
MACH_RCV_TOO_LARGE = 0x10004004
MACH_TRAILER_SIZE = 8

U64_MAX = (1 << 64) - 1

ERRNO = {"ENOENT": 2, "EBADF": 9, "ENOMEM": 12, "EEXIST": 17, "EINVAL": 22,
         "EMFILE": 24, "ENOSPC": 28, "EPIPE": 32, "ENOTSUP": 45}

FIRST_FD = 3
LAST_FD = 15
PIPE_CAPACITY = 64
MAX_KQUEUES = 6
MAX_KNOTES = 16
MAX_WAITS = 4
MAX_PORTS = 4
PORT_QUEUE_LIMIT = 4
MAX_CHANGES = 64
MAX_EVENTS = 64
SERVICE_NEVENTS = 8
NS_PER_MS = 1000000

FILTER_NAMES = {"read": EVFILT_READ, "write": EVFILT_WRITE, "timer": EVFILT_TIMER,
                "machport": EVFILT_MACHPORT, "user": EVFILT_USER, "proc": -5,
                "workloop": -17}
FILTER_PRINT = {EVFILT_READ: "read", EVFILT_WRITE: "write", EVFILT_TIMER: "timer",
                EVFILT_MACHPORT: "machport", EVFILT_USER: "user"}
FLAG_NAMES = {"add": EV_ADD, "delete": EV_DELETE, "enable": EV_ENABLE,
              "disable": EV_DISABLE, "oneshot": EV_ONESHOT, "clear": EV_CLEAR,
              "receipt": EV_RECEIPT, "dispatch": EV_DISPATCH,
              "udata_specific": EV_UDATA_SPECIFIC, "vanished": EV_VANISHED}
FLAG_PRINT_ORDER = (("oneshot", EV_ONESHOT), ("clear", EV_CLEAR),
                    ("receipt", EV_RECEIPT), ("dispatch", EV_DISPATCH),
                    ("udata_specific", EV_UDATA_SPECIFIC),
                    ("vanished", EV_VANISHED), ("error", EV_ERROR), ("eof", EV_EOF))
FFLAG_NAMES = {"trigger": NOTE_TRIGGER, "ffand": NOTE_FFAND, "ffor": NOTE_FFOR,
               "ffcopy": NOTE_FFCOPY, "seconds": NOTE_SECONDS,
               "useconds": NOTE_USECONDS, "nseconds": NOTE_NSECONDS,
               "absolute": NOTE_ABSOLUTE, "leeway": NOTE_LEEWAY,
               "critical": NOTE_CRITICAL, "background": NOTE_BACKGROUND,
               "continuous": NOTE_MACH_CONTINUOUS_TIME, "machtime": NOTE_MACHTIME,
               "rcv_msg": MACH_RCV_MSG, "rcv_large": MACH_RCV_LARGE}
KFLAG_NAMES = {"immediate": KEVENT_FLAG_IMMEDIATE,
               "error_events": KEVENT_FLAG_ERROR_EVENTS,
               "workq": KEVENT_FLAG_WORKQ, "workloop": KEVENT_FLAG_WORKLOOP,
               "must_exist": KEVENT_FLAG_MUST_EXIST,
               "must_not_exist": KEVENT_FLAG_MUST_NOT_EXIST}


class SysError(Exception):
    def __init__(self, name):
        super().__init__(name)
        self.name = name


class TraceError(Exception):
    pass


# ---------------------------------------------------------------------------
# Descriptors (F07 layer, F01 lowest-free numbering)


class Pipe:
    def __init__(self):
        self.buffered = 0
        self.read_open = True
        self.write_open = True
        self.read_fd = None
        self.write_fd = None


class OpenFile:
    PIPE_READ = "pipe-read"
    PIPE_WRITE = "pipe-write"
    KQUEUE = "kqueue"
    CONSOLE = "console"

    def __init__(self, kind, pipe=None):
        self.kind = kind
        self.pipe = pipe
        self.kqueue = None


class DescriptorTable:
    def __init__(self):
        # MODEL CHOICE A21: 0-2 are open console descriptors with neither a
        # read nor a write side (knotes on them: EINVAL; pipe I/O: EBADF).
        self.files = {fd: OpenFile(OpenFile.CONSOLE) for fd in (0, 1, 2)}

    def free_fds(self, count):
        free = [fd for fd in range(FIRST_FD, LAST_FD + 1) if fd not in self.files]
        if len(free) < count:
            raise SysError("EMFILE")
        return free[:count]

    def lookup(self, fd):
        return self.files.get(fd)

    def new_pipe(self):
        rfd, wfd = self.free_fds(2)
        p = Pipe()
        p.read_fd, p.write_fd = rfd, wfd
        self.files[rfd] = OpenFile(OpenFile.PIPE_READ, p)
        self.files[wfd] = OpenFile(OpenFile.PIPE_WRITE, p)
        return rfd, wfd

    @staticmethod
    def side(f, filt):
        if f is None:
            return None
        if f.kind == OpenFile.PIPE_READ and filt == EVFILT_READ:
            return f.pipe.buffered, not f.pipe.write_open
        if f.kind == OpenFile.PIPE_WRITE and filt == EVFILT_WRITE:
            return PIPE_CAPACITY - f.pipe.buffered, not f.pipe.read_open
        return None

    @staticmethod
    def ready(side):
        return side is not None and (side[0] > 0 or side[1])

    def write(self, fd, n):
        f = self.files.get(fd)
        if f is None or f.kind != OpenFile.PIPE_WRITE:
            raise SysError("EBADF")
        if not f.pipe.read_open:
            raise SysError("EPIPE")
        acc = min(n, PIPE_CAPACITY - f.pipe.buffered)
        f.pipe.buffered += acc
        return acc, f.pipe.read_fd

    def read(self, fd, n):
        f = self.files.get(fd)
        if f is None or f.kind != OpenFile.PIPE_READ:
            raise SysError("EBADF")
        taken = min(n, f.pipe.buffered)
        f.pipe.buffered -= taken
        return taken, (f.pipe.write_fd if f.pipe.write_open else None)

    def close(self, fd):
        f = self.files.pop(fd, None)
        if f is None:
            raise SysError("EBADF")
        peer = None
        if f.kind == OpenFile.PIPE_READ:
            f.pipe.read_open = False
            if f.pipe.write_open:
                peer = f.pipe.write_fd
        elif f.kind == OpenFile.PIPE_WRITE:
            f.pipe.write_open = False
            if f.pipe.read_open:
                peer = f.pipe.read_fd
        return f, peer


# ---------------------------------------------------------------------------
# Port fake


class Port:
    def __init__(self, name):
        self.name = name
        self.messages = []  # sizes


# ---------------------------------------------------------------------------
# Kernel objects


class Kqueue:
    FD, WQ, WL = "fd", "wq", "wl"

    def __init__(self, serial, kind, fd=None, wlid=None):
        self.serial = serial
        self.kind = kind
        self.fd = fd
        self.wlid = wlid
        self.alive = True
        self.queue = []
        self.request = False

    def qname(self):
        return "wq" if self.kind == Kqueue.WQ else "wl:%d" % self.wlid


class Knote:
    def __init__(self, serial, kq, ident, filt, specific, f):
        self.serial = serial
        self.kq = kq
        self.ident = ident
        self.filter = filt
        self.specific = specific
        self.file = f
        self.flags = 0
        self.udata = 0
        self.qos = 0
        self.enabled = True
        self.active = False
        # TIMER
        self.period = 0
        self.deadline = 0
        self.armed = False
        self.absolute = False
        self.expirations = 0
        # USER
        self.triggered = False
        self.saved_fflags = 0
        # MACHPORT
        self.rcv_options = 0
        self.buffer = 0
        self.size = 0
        self.vanished = False

    def key(self):
        return (self.kq.serial, self.ident, self.filter, self.specific)


class Change:
    def __init__(self, filt, ident, flags, fflags, data, udata, qos, ext0, ext1):
        self.filter = filt
        self.ident = ident
        self.flags = flags
        self.fflags = fflags
        self.data = data
        self.udata = udata
        self.qos = qos
        self.ext0 = ext0
        self.ext1 = ext1


class Wait:
    def __init__(self, name, seq, deadline, kq, nevents, call):
        self.name = name
        self.seq = seq
        self.deadline = deadline
        self.kq = kq
        self.nevents = nevents
        self.call = call


def sat(v):
    return U64_MAX if v > U64_MAX else v


def user_fflags_op(saved, fflags):
    v = fflags & NOTE_FFLAGSMASK
    op = fflags & NOTE_FFCTRLMASK
    if op == NOTE_FFAND:
        return saved & v
    if op == NOTE_FFOR:
        return saved | v
    if op == NOTE_FFCOPY:
        return v
    return saved


def timer_spec(fflags, data):
    """Section 4 TIMER spec. Returns (v_ns, absolute) or raises (A19)."""
    if data < 0:
        raise SysError("EINVAL")
    units = fflags & TIMER_UNITS
    if units & (units - 1):
        raise SysError("EINVAL")
    if fflags & ~TIMER_ALLOWED:
        raise SysError("ENOTSUP")
    if units == NOTE_MACHTIME:
        v = data * TIMEBASE_NUMER // TIMEBASE_DENOM
    else:
        v = data * {0: NS_PER_MS, NOTE_SECONDS: 1000000000,
                    NOTE_USECONDS: 1000, NOTE_NSECONDS: 1}[units]
    return sat(v), bool(fflags & NOTE_ABSOLUTE)


# ---------------------------------------------------------------------------
# The K04 engine model


class Model:
    def __init__(self):
        self.fds = DescriptorTable()
        self.now = 0
        self.kqueues = []          # live kqueues, all kinds
        self.workq = None
        self.workloops = {}        # id -> Kqueue
        self.knotes = {}           # key -> Knote (insertion = creation order)
        self.waits = {}            # name -> Wait
        self.ports = {}            # name -> Port
        self.ports_created = 0
        self.serial = 0
        self.block_seq = 0
        self.woken = set()
        self.requests = []
        self.unsupported = []
        self.stale_drops = 0
        self.rewaits = 0

    def _serial(self):
        self.serial += 1
        return self.serial

    # -- per-operation side output ------------------------------------------

    def take_side_lines(self):
        lines = []
        if self.woken:
            ws = sorted(self.woken, key=lambda w: w.seq)
            lines.append("wake " + " ".join(w.name for w in ws))
        lines.extend("request " + q for q in self.requests)
        lines.extend("unsupported " + u for u in self.unsupported)
        self.woken = set()
        self.requests = []
        self.unsupported = []
        return lines

    def _wake(self, w):
        if self.waits.get(w.name) is w:
            self.woken.add(w)

    def _wake_kqueue(self, kq):
        for w in list(self.waits.values()):
            if w.kq is kq:
                self._wake(w)

    # -- kqueue table ---------------------------------------------------------

    def _new_kqueue(self, kind, fd=None, wlid=None):
        kq = Kqueue(self._serial(), kind, fd, wlid)
        self.kqueues.append(kq)
        return kq

    def new_fd_kqueue(self):
        if len(self.kqueues) >= MAX_KQUEUES:
            raise SysError("EMFILE")
        (fd,) = self.fds.free_fds(1)
        f = OpenFile(OpenFile.KQUEUE)
        self.fds.files[fd] = f
        kq = self._new_kqueue(Kqueue.FD, fd=fd)
        f.kqueue = kq
        return fd

    def _destroy_kqueue(self, kq):
        for kn in list(self.knotes.values()):
            if kn.kq is kq:
                self._remove_knote(kn)
        kq.alive = False
        kq.request = False
        self.kqueues.remove(kq)
        if kq.kind == Kqueue.WL:
            del self.workloops[kq.wlid]

    def _maybe_destroy_workloop(self, kq):
        if kq.kind != Kqueue.WL or not kq.alive or kq.request:
            return
        if any(kn.kq is kq for kn in self.knotes.values()):
            return
        self._destroy_kqueue(kq)

    # -- knote queue ----------------------------------------------------------

    def _activate(self, kn):
        if not kn.active:
            kn.active = True
            kn.kq.queue.append(kn)
        kq = kn.kq
        if kq.kind == Kqueue.FD:
            self._wake_kqueue(kq)
        elif not kq.request:  # MODEL CHOICE A4
            kq.request = True
            self.requests.append(kq.qname())

    def _deactivate(self, kn):
        if kn.active:
            kn.active = False
            kn.kq.queue.remove(kn)

    def _requeue_back(self, kn):
        kn.kq.queue.remove(kn)
        kn.kq.queue.append(kn)

    def _remove_knote(self, kn):
        self._deactivate(kn)
        del self.knotes[kn.key()]

    def _fire_timer(self, kn):
        if kn.absolute:
            kn.expirations = 1
            kn.armed = False
        else:
            n = (self.now - kn.deadline) // kn.period + 1
            kn.expirations += n
            kn.deadline = sat(kn.deadline + n * kn.period)
        self._activate(kn)

    def _port_ready(self, kn):
        p = self.ports.get(kn.ident)
        return p is not None and len(p.messages) > 0

    def _activation_check(self, kn):
        if kn.filter == EVFILT_USER:
            if kn.triggered:
                self._activate(kn)
        elif kn.filter == EVFILT_TIMER:
            if kn.armed and kn.deadline <= self.now:
                self._fire_timer(kn)
            if kn.expirations > 0:
                self._activate(kn)
        elif kn.filter == EVFILT_MACHPORT:
            if kn.vanished or self._port_ready(kn):
                self._activate(kn)
        else:
            if DescriptorTable.ready(DescriptorTable.side(kn.file, kn.filter)):
                self._activate(kn)

    # -- applying one change (section 4 a-i) ----------------------------------

    def _apply_change(self, kq, ch):
        filt, flags = ch.filter, ch.flags
        if filt not in IMPLEMENTED_FILTERS:
            if filt in KNOWN_UNSUPPORTED_FILTERS:
                self.unsupported.append("kevent_filter_%d" % abs(filt))
                raise SysError("ENOTSUP")
            raise SysError("EINVAL")
        if flags & ~ACCEPTED_CHANGE_FLAGS:
            raise SysError("ENOTSUP")
        if flags & EV_VANISHED and not flags & EV_UDATA_SPECIFIC:
            raise SysError("EINVAL")
        specific = ch.udata if flags & EV_UDATA_SPECIFIC else None
        key = (kq.serial, ch.ident, filt, specific)
        kn = self.knotes.get(key)
        if flags & EV_DELETE:
            if kn is None:
                raise SysError("ENOENT")
            self._remove_knote(kn)
            return
        f = None
        spec = None
        if filt in RW:
            if ch.fflags != 0:
                raise SysError("ENOTSUP")
            f = self.fds.lookup(ch.ident)
            if f is None:
                raise SysError("EBADF")
            if DescriptorTable.side(f, filt) is None:
                raise SysError("EINVAL")
        elif filt == EVFILT_MACHPORT:
            if ch.fflags & ~MACHPORT_ALLOWED:
                raise SysError("ENOTSUP")
            if ch.fflags & MACH_RCV_MSG and ch.ext0 == 0:  # MODEL CHOICE A18
                self.unsupported.append("kevent_rcv_stack")
                raise SysError("ENOTSUP")
            if ch.ident > 0xFFFFFFFF or ch.ident not in self.ports:
                raise SysError("EINVAL")  # MODEL CHOICE A8 (vanished too)
        elif filt == EVFILT_TIMER and flags & EV_ADD:
            spec = timer_spec(ch.fflags, ch.data)  # MODEL CHOICE A19
        created = False
        if kn is None:
            if not flags & EV_ADD:
                raise SysError("ENOENT")
            if len(self.knotes) >= MAX_KNOTES:
                raise SysError("ENOMEM")
            kn = Knote(self._serial(), kq, ch.ident, filt, specific, f)
            self.knotes[key] = kn
            created = True
        if (not created and not flags & (EV_ADD | EV_ENABLE | EV_DISABLE)
                and filt != EVFILT_USER):
            return
        if flags & EV_ADD:
            kn.flags = flags & PERSISTENT_FLAGS
            kn.udata = ch.udata
            kn.qos = ch.qos
            if filt == EVFILT_TIMER:
                v, absolute = spec
                if absolute:
                    kn.deadline = v
                    kn.absolute = True
                    kn.period = 0
                else:
                    kn.period = max(1, v)
                    kn.deadline = sat(self.now + v)
                    kn.absolute = False
                kn.armed = True
                kn.expirations = 0
                self._deactivate(kn)
            elif filt == EVFILT_USER:
                kn.saved_fflags = user_fflags_op(kn.saved_fflags, ch.fflags)
            elif filt == EVFILT_MACHPORT:
                kn.rcv_options = ch.fflags
                kn.buffer = ch.ext0
                kn.size = ch.ext1
        elif filt == EVFILT_USER:
            kn.saved_fflags = user_fflags_op(kn.saved_fflags, ch.fflags)
        if filt == EVFILT_USER and ch.fflags & NOTE_TRIGGER:
            kn.triggered = True
        if flags & EV_DISABLE:
            kn.enabled = False
            self._deactivate(kn)
        elif flags & EV_ENABLE:
            kn.enabled = True
        if kn.enabled:
            self._activation_check(kn)

    # -- collect (section 5) --------------------------------------------------

    def _collect(self, kq, nevents):
        out = []
        for kn in list(kq.queue):
            if len(out) >= nevents:
                break
            if not kn.active or self.knotes.get(kn.key()) is not kn:
                continue
            rep = REPORTED_FLAGS & kn.flags
            fflags, data, ext0, ext1 = 0, 0, 0, 0
            removed = False
            if kn.filter in RW:
                if self.fds.lookup(kn.ident) is not kn.file:
                    self.stale_drops += 1
                    self._remove_knote(kn)
                    continue
                side = DescriptorTable.side(kn.file, kn.filter)
                if not DescriptorTable.ready(side):
                    self._deactivate(kn)
                    continue
                data = side[0]
                if side[1]:
                    rep |= EV_EOF
                if kn.flags & EV_CLEAR:
                    self._deactivate(kn)
                else:
                    self._requeue_back(kn)
            elif kn.filter == EVFILT_TIMER:
                data = kn.expirations
                kn.expirations = 0
                self._deactivate(kn)
            elif kn.filter == EVFILT_USER:
                fflags = kn.saved_fflags
                if kn.flags & EV_CLEAR:
                    kn.triggered = False
                    kn.saved_fflags = 0
                    self._deactivate(kn)
                else:
                    self._requeue_back(kn)
            else:  # MACHPORT
                if kn.vanished:
                    rep |= EV_VANISHED | EV_EOF  # MODEL CHOICE A16
                    self._remove_knote(kn)
                    removed = True
                else:
                    port = self.ports.get(kn.ident)
                    if port is None or not port.messages:
                        self._deactivate(kn)
                        continue
                    if kn.rcv_options & MACH_RCV_MSG:
                        size = port.messages[0] + MACH_TRAILER_SIZE  # A14
                        ext0 = kn.buffer
                        ext1 = size
                        if size <= kn.size:
                            port.messages.pop(0)
                            fflags = MACH_MSG_SUCCESS
                        else:
                            fflags = MACH_RCV_TOO_LARGE
                            if not kn.rcv_options & MACH_RCV_LARGE:
                                port.messages.pop(0)
                        # MODEL CHOICE A7: no port_changed here.
                    else:
                        data = len(port.messages)
                    if kn.flags & EV_CLEAR:
                        self._deactivate(kn)
                    else:
                        self._requeue_back(kn)
            out.append((kn.ident, kn.filter, rep, fflags, data, kn.udata, kn.qos,
                        ext0, ext1))
            if removed:
                continue
            if kn.flags & EV_ONESHOT:
                self._remove_knote(kn)
            elif kn.flags & EV_DISPATCH:
                kn.enabled = False
                self._deactivate(kn)
        return out

    def _service_collect(self, kq, nevents):
        kq.request = False
        out = self._collect(kq, nevents)
        if kq.queue and not kq.request:
            kq.request = True
            self.requests.append(kq.qname())
        return out

    # -- calls (section 1) ----------------------------------------------------

    def _resolve_target(self, call, target, kflags):
        """Returns (kq, effective_timeout_ns_or_None, is_service_queue)."""
        workq = kflags & KEVENT_FLAG_WORKQ
        wl = kflags & KEVENT_FLAG_WORKLOOP
        dyn = kflags & KEVENT_FLAG_DYNAMIC
        if call in ("64", "qos") and not workq:
            # MODEL CHOICE A1: EINVAL flag checks before EBADF.
            if wl or dyn:
                raise SysError("EINVAL")
            f = self.fds.lookup(target)
            if f is None or f.kind != OpenFile.KQUEUE or not f.kqueue.alive:
                raise SysError("EBADF")
            return f.kqueue
        if call == "64":  # with WORKQ
            raise SysError("EINVAL")
        if call == "qos":  # with WORKQ
            if wl or dyn:
                raise SysError("EINVAL")
            if target != -1:
                raise SysError("EINVAL")
            if self.workq is None:
                if len(self.kqueues) >= MAX_KQUEUES:
                    raise SysError("ENOMEM")
                self.workq = self._new_kqueue(Kqueue.WQ)
            return self.workq
        # id
        if not wl or workq:
            raise SysError("EINVAL")
        if target == 0:
            raise SysError("EINVAL")
        if (kflags & KEVENT_FLAG_DYNAMIC) == KEVENT_FLAG_DYNAMIC:
            raise SysError("EINVAL")
        kq = self.workloops.get(target)
        if kflags & KEVENT_FLAG_MUST_EXIST and kq is None:
            raise SysError("ENOENT")
        if kflags & KEVENT_FLAG_MUST_NOT_EXIST and kq is not None:
            # MODEL CHOICE A6: the destroy check still runs.
            self._maybe_destroy_workloop(kq)
            raise SysError("EEXIST")
        if kq is None:
            if len(self.kqueues) >= MAX_KQUEUES:
                raise SysError("ENOMEM")
            kq = self._new_kqueue(Kqueue.WL, wlid=target)
            self.workloops[target] = kq
        return kq

    def kevent(self, call, name, target, nevents, timeout_ns, kflags, changes):
        if len(changes) > MAX_CHANGES or nevents > MAX_EVENTS:
            raise SysError("EINVAL")
        if kflags & ~SUPPORTED_KFLAGS:
            self.unsupported.append("kevent_flag")
            raise SysError("ENOTSUP")
        kq = self._resolve_target(call, target, kflags)
        try:
            return self._kevent_on(kq, call, name, nevents, timeout_ns, kflags, changes)
        finally:
            if call == "id":
                self._maybe_destroy_workloop(kq)

    def _kevent_on(self, kq, call, name, nevents, timeout_ns, kflags, changes):
        if kq.kind != Kqueue.FD or kflags & KEVENT_FLAG_IMMEDIATE:
            timeout_ns = 0
        elif call == "qos":
            timeout_ns = None
        out = []
        wrote = False
        for ch in changes:
            err = None
            try:
                self._apply_change(kq, ch)
            except SysError as e:
                err = e.name
            if err is not None or ch.flags & EV_RECEIPT:
                if len(out) < nevents:
                    out.append((ch.ident, ch.filter, EV_ERROR, 0,
                                ERRNO[err] if err else 0, ch.udata, 0, 0, 0))
                    wrote = True
                elif err is not None:
                    raise SysError(err)
        if wrote or nevents == 0 or kflags & KEVENT_FLAG_ERROR_EVENTS:
            return "done", out
        if kq.kind == Kqueue.FD:
            out = self._collect(kq, nevents)
        else:
            out = self._service_collect(kq, nevents)
        if out or timeout_ns == 0:
            return "done", out
        if len(self.waits) >= MAX_WAITS:
            raise SysError("ENOMEM")
        self.block_seq += 1
        deadline = None if timeout_ns is None else self.now + timeout_ns
        self.waits[name] = Wait(name, self.block_seq, deadline, kq, nevents, call)
        return "blocked", None

    def service(self, q):
        if q == "wq":
            kq = self.workq
        else:
            kq = self.workloops.get(q)
        if kq is None or not kq.alive:
            raise SysError("ENOENT")
        out = self._service_collect(kq, SERVICE_NEVENTS)
        self._maybe_destroy_workloop(kq)
        return out

    # -- waits (section 8) ----------------------------------------------------

    def resume(self, name):
        w = self.waits[name]
        if not w.kq.alive:
            del self.waits[name]
            return w, "err", "EBADF"
        out = self._collect(w.kq, w.nevents)
        if out or (w.deadline is not None and w.deadline <= self.now):
            del self.waits[name]
            return w, "done", out
        self.rewaits += 1
        return w, "blocked", None

    def cancel(self, name):
        return self.waits.pop(name, None) is not None

    # -- time (section 7) -----------------------------------------------------

    def set_clock(self, ns):
        self.now = ns
        due = [kn for kn in self.knotes.values()
               if kn.filter == EVFILT_TIMER and kn.enabled and kn.armed
               and kn.deadline <= ns]
        for kn in sorted(due, key=lambda k: (k.deadline, k.serial)):
            if self.knotes.get(kn.key()) is kn:
                self._fire_timer(kn)
        for w in list(self.waits.values()):
            if w.deadline is not None and w.deadline <= ns:
                self._wake(w)

    # -- hooks (section 9) ----------------------------------------------------

    def fd_closed(self, fd, f):
        for kn in list(self.knotes.values()):
            if kn.ident == fd and kn.filter in RW:
                self._remove_knote(kn)
        if f.kind == OpenFile.KQUEUE and f.kqueue is not None and f.kqueue.alive:
            kq = f.kqueue
            self._destroy_kqueue(kq)
            self._wake_kqueue(kq)

    def fd_changed(self, fd):
        f = self.fds.lookup(fd)
        for kn in list(self.knotes.values()):  # MODEL CHOICE A9
            if (kn.ident == fd and kn.filter in RW and kn.file is f and kn.enabled
                    and DescriptorTable.ready(DescriptorTable.side(f, kn.filter))):
                self._activate(kn)

    def port_changed(self, name):
        p = self.ports.get(name)
        if p is None or not p.messages:
            return
        for kn in list(self.knotes.values()):  # MODEL CHOICE A9
            if (kn.filter == EVFILT_MACHPORT and kn.ident == name and kn.enabled
                    and not kn.vanished):
                self._activate(kn)

    def port_gone(self, name):
        for kn in list(self.knotes.values()):
            if kn.filter != EVFILT_MACHPORT or kn.ident != name:
                continue
            if kn.flags & EV_VANISHED:
                kn.vanished = True
                if kn.enabled:
                    self._activate(kn)
            else:
                self._remove_knote(kn)

    # -- ports ----------------------------------------------------------------

    def new_port(self):
        if len(self.ports) >= MAX_PORTS:
            raise SysError("ENOMEM")
        self.ports_created += 1  # MODEL CHOICE A12
        name = self.ports_created * 0x100 + 3
        self.ports[name] = Port(name)
        return name

    # -- invariants -----------------------------------------------------------

    def check(self):
        problems = []
        if self.stale_drops:
            problems.append("stale_drops=%d" % self.stale_drops)
        for kn in self.knotes.values():
            if not kn.kq.alive:
                problems.append("knote on dead kqueue")
            if kn.filter in RW and self.fds.lookup(kn.ident) is not kn.file:
                problems.append("stale knote %d" % kn.ident)
            if kn.active and not kn.enabled:
                problems.append("active but disabled")
            if kn.active != (kn in kn.kq.queue):
                problems.append("queue mismatch")
            if kn.filter == EVFILT_TIMER and kn.active and kn.expirations == 0:
                problems.append("timer active without expirations")
            if (kn.filter == EVFILT_MACHPORT and not kn.vanished
                    and kn.ident not in self.ports):
                problems.append("machport knote on dead port")
        for kq in self.kqueues:
            if kq.kind == Kqueue.FD and kq.request:
                problems.append("request on descriptor kqueue")
        if (len(self.knotes) > MAX_KNOTES or len(self.waits) > MAX_WAITS
                or len(self.kqueues) > MAX_KQUEUES):
            problems.append("limit exceeded")
        return problems


# ---------------------------------------------------------------------------
# Trace parsing and printing (section 10)


def parse_int(tok, what):
    try:
        if not tok or tok.strip() != tok or "_" in tok:
            raise ValueError
        return int(tok, 10)
    except ValueError:
        raise TraceError("bad %s %r" % (what, tok))


def parse_nonneg(tok, what, limit=None):
    v = parse_int(tok, what)
    if v < 0:
        raise TraceError("negative %s %r" % (what, tok))
    if limit is not None and v > limit:
        raise TraceError("%s out of range %r" % (what, tok))
    return v


def parse_names(tok, table, what, allow_hex=True):
    if tok == "0":
        return 0
    value = 0
    for part in tok.split("|"):
        if part in table:
            value |= table[part]
        elif allow_hex and part.lower().startswith("0x"):
            try:
                value |= int(part[2:], 16)
            except ValueError:
                raise TraceError("bad %s %r" % (what, part))
        else:
            raise TraceError("bad %s %r" % (what, part))
    return value


def parse_change(tok, call):
    fields = tok.split(",")
    if not 6 <= len(fields) <= 9:
        raise TraceError("change needs 6 to 9 fields: %r" % tok)
    fields += ["0"] * (9 - len(fields))
    f, ident, flags, fflags, data, udata, qos, ext0, ext1 = fields
    filt = FILTER_NAMES[f] if f in FILTER_NAMES else parse_int(f, "filter")
    if not -32768 <= filt <= 32767:
        raise TraceError("filter out of range %r" % f)
    flags_v = parse_names(flags, FLAG_NAMES, "flags")
    fflags_v = parse_names(fflags, FFLAG_NAMES, "fflags")
    if flags_v > 0xFFFF or fflags_v > 0xFFFFFFFF:
        raise TraceError("flags out of range %r" % tok)
    data_v = parse_int(data, "data")
    if not -(1 << 63) <= data_v < (1 << 63):
        raise TraceError("data out of range %r" % data)
    qos_v = parse_int(qos, "qos")
    if not -(1 << 31) <= qos_v < (1 << 31):
        raise TraceError("qos out of range %r" % qos)
    if call == "64":
        qos_v = 0  # MODEL CHOICE A2: kevent64_s has no qos field
    return Change(filt, parse_nonneg(ident, "ident", U64_MAX), flags_v, fflags_v,
                  data_v, parse_nonneg(udata, "udata", U64_MAX), qos_v,
                  parse_nonneg(ext0, "ext0", U64_MAX),
                  parse_nonneg(ext1, "ext1", U64_MAX))


def fmt_filter(filt):
    return FILTER_PRINT.get(filt, str(filt))


def fmt_bits(value, order):
    names = [n for n, bit in order if value & bit]
    return "|".join(names) if names else "0"


def result_lines(op, name, events, call):
    lines = ["%s %s = %d" % (op, name, len(events))]
    for ident, filt, flags, fflags, data, udata, qos, ext0, ext1 in events:
        if call == "64":
            qos = 0
        lines.append("  ev %d %s %s 0x%x %d %d %d %d %d" % (
            ident, fmt_filter(filt), fmt_bits(flags, FLAG_PRINT_ORDER), fflags,
            data, udata, qos, ext0, ext1))
    return lines


class TraceRunner:
    def __init__(self):
        self.m = Model()
        self.clock_ms = 0

    def run(self, path):
        out = []
        with open(path, encoding="utf-8") as fh:
            for lineno, raw in enumerate(fh, 1):
                line = raw.split("#", 1)[0].strip()
                if not line:
                    continue
                try:
                    out.extend(self.step(line.split()))
                except TraceError as e:
                    raise TraceError("%s:%d: %s: %s" % (path, lineno, e, raw.strip()))
        return out

    def step(self, tok):
        handler = getattr(self, "op_" + tok[0], None)
        if handler is None:
            raise TraceError("unknown operation %r" % tok[0])
        lines = handler(tok[1:])
        return lines + self.m.take_side_lines()

    @staticmethod
    def _nargs(args, n, usage):
        if len(args) != n:
            raise TraceError("usage: " + usage)

    # -- descriptors ----------------------------------------------------------

    def op_pipe(self, args):
        self._nargs(args, 0, "pipe")
        try:
            r, w = self.m.fds.new_pipe()
        except SysError as e:
            return ["pipe err " + e.name]
        return ["pipe %d %d" % (r, w)]

    def op_write(self, args):
        self._nargs(args, 2, "write <fd> <n>")
        fd, n = parse_int(args[0], "fd"), parse_nonneg(args[1], "count")
        try:
            acc, rfd = self.m.fds.write(fd, n)
        except SysError as e:
            return ["write %d err %s" % (fd, e.name)]
        self.m.fd_changed(rfd)
        return ["write %d %d" % (fd, acc)]

    def op_read(self, args):
        self._nargs(args, 2, "read <fd> <n>")
        fd, n = parse_int(args[0], "fd"), parse_nonneg(args[1], "count")
        try:
            taken, wfd = self.m.fds.read(fd, n)
        except SysError as e:
            return ["read %d err %s" % (fd, e.name)]
        if wfd is not None:
            self.m.fd_changed(wfd)
        return ["read %d %d" % (fd, taken)]

    def op_close(self, args):
        self._nargs(args, 1, "close <fd>")
        fd = parse_int(args[0], "fd")
        try:
            f, peer = self.m.fds.close(fd)
        except SysError as e:
            return ["close %d err %s" % (fd, e.name)]
        self.m.fd_closed(fd, f)
        if peer is not None:
            self.m.fd_changed(peer)
        return ["close %d ok" % fd]

    def op_kqueue(self, args):
        self._nargs(args, 0, "kqueue")
        try:
            return ["kqueue %d" % self.m.new_fd_kqueue()]
        except SysError as e:
            return ["kqueue err " + e.name]

    # -- ports ----------------------------------------------------------------

    def op_port(self, args):
        self._nargs(args, 0, "port")
        try:
            return ["port %d" % self.m.new_port()]
        except SysError as e:
            return ["port err " + e.name]

    def op_send(self, args):
        self._nargs(args, 2, "send <name> <size>")
        name, size = parse_nonneg(args[0], "port"), parse_nonneg(args[1], "size")
        p = self.m.ports.get(name)
        if p is None:
            return ["send %d err EINVAL" % name]
        if len(p.messages) >= PORT_QUEUE_LIMIT:
            return ["send %d err ENOSPC" % name]
        p.messages.append(size)
        self.m.port_changed(name)
        return ["send %d ok" % name]

    def op_recv(self, args):
        self._nargs(args, 1, "recv <name>")
        name = parse_nonneg(args[0], "port")
        p = self.m.ports.get(name)
        if p is None:
            return ["recv %d err EINVAL" % name]
        if not p.messages:
            return ["recv %d empty" % name]
        size = p.messages.pop(0)
        self.m.port_changed(name)
        return ["recv %d %d" % (name, size)]

    def op_destroy(self, args):
        self._nargs(args, 1, "destroy <name>")
        name = parse_nonneg(args[0], "port")
        if name not in self.m.ports:
            return ["destroy %d err EINVAL" % name]
        del self.m.ports[name]
        self.m.port_gone(name)
        return ["destroy %d ok" % name]

    # -- kevent ---------------------------------------------------------------

    def op_kevent(self, args):
        if len(args) < 6:
            raise TraceError("usage: kevent <call> <name> <target> <nevents> "
                             "<timeout> <kflags> [change...]")
        call, name = args[0], args[1]
        if call not in ("64", "qos", "id"):
            raise TraceError("bad call %r" % call)
        if name in self.m.waits:
            raise TraceError("name %r is still blocked" % name)
        if call == "id":
            target = parse_nonneg(args[2], "id", U64_MAX)
        else:
            target = parse_int(args[2], "target")
        nevents = parse_nonneg(args[3], "nevents")
        if call == "64":
            timeout = None if args[4] == "inf" else (
                parse_nonneg(args[4], "timeout") * NS_PER_MS)
        else:
            if args[4] != "-":
                raise TraceError("timeout must be '-' for %s" % call)
            timeout = None
        kflags = parse_names(args[5], KFLAG_NAMES, "kflags")
        if kflags > 0xFFFFFFFF:
            raise TraceError("kflags out of range %r" % args[5])
        changes = [parse_change(c, call) for c in args[6:]]
        try:
            status, events = self.m.kevent(call, name, target, nevents, timeout,
                                           kflags, changes)
        except SysError as e:
            return ["kevent %s err %s" % (name, e.name)]
        if status == "blocked":
            return ["kevent %s blocked" % name]
        return result_lines("kevent", name, events, call)

    def op_service(self, args):
        self._nargs(args, 1, "service <q>")
        q = args[0]
        if q == "wq":
            key = "wq"
        elif q.startswith("wl:"):
            key = parse_nonneg(q[3:], "workloop id", U64_MAX)
        else:
            raise TraceError("bad queue %r" % q)
        try:
            events = self.m.service(key)
        except SysError as e:
            return ["service %s err %s" % (q, e.name)]
        return result_lines("service", q, events, "qos")  # MODEL CHOICE A10

    def op_resume(self, args):
        self._nargs(args, 1, "resume <name>")
        name = args[0]
        if name not in self.m.waits:
            return ["resume %s err ENOWAIT" % name]
        w, status, payload = self.m.resume(name)
        if status == "err":
            return ["kevent %s err %s" % (name, payload)]
        if status == "blocked":
            return ["kevent %s blocked" % name]
        return result_lines("kevent", name, payload, w.call)

    def op_cancel(self, args):
        self._nargs(args, 1, "cancel <name>")
        return ["cancel %s %s" % (args[0], "live" if self.m.cancel(args[0]) else "dead")]

    def op_clock(self, args):
        self._nargs(args, 1, "clock <ms>")
        ms = parse_nonneg(args[0], "clock")
        if ms < self.clock_ms:  # MODEL CHOICE A13
            raise TraceError("clock goes backwards (%d < %d)" % (ms, self.clock_ms))
        self.clock_ms = ms
        self.m.set_clock(ms * NS_PER_MS)
        return []

    def op_check(self, args):
        self._nargs(args, 0, "check")
        problems = self.m.check()
        counts = "kqueues=%d knotes=%d waits=%d" % (
            len(self.m.kqueues), len(self.m.knotes), len(self.m.waits))
        if problems:
            return ["check fail %s %s" % (counts, "; ".join(problems))]
        return ["check ok " + counts]


def main(argv):
    if not argv:
        sys.stderr.write("usage: model.py FILE.trace [FILE.trace ...]\n")
        return 2
    several = len(argv) > 1
    for path in argv:
        try:
            lines = TraceRunner().run(path)
        except TraceError as e:
            sys.stderr.write("model.py: malformed trace: %s\n" % e)
            return 2
        except OSError as e:
            sys.stderr.write("model.py: %s\n" % e)
            return 2
        if several:
            print("== " + os.path.basename(path))
        for line in lines:
            print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
