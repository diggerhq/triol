#!/usr/bin/env python3
"""Independent reference model of the F07 event subsystem (kqueue, kevent, poll).

This model was written from kernel/events/SEMANTICS.md only, without reading
the Rust implementation or its tests. It replays `vectors/*.trace` files and
prints the output lines defined in SEMANTICS.md section 9, so its output can be
diffed byte for byte against the Rust hub.

Usage:
    python3 -I tools/model.py FILE.trace [FILE.trace ...]

With several files, each file's output is preceded by `== <basename>`. Every
file starts from a fresh state. A malformed trace line stops the run with a
message on stderr and exit status 2.

Structure:
    DescriptorTable  pipes, kqueue descriptors, readiness (sections 2 and 8)
    Hub              kqueues, knotes, waits, clock (sections 3 to 8)
    TraceRunner      trace parser and printer (section 9)

Resolutions of points the spec leaves open are marked "MODEL CHOICE".
Standard library only.
"""

import os
import sys

# ---------------------------------------------------------------------------
# Constants (SEMANTICS.md sections 1, 3, 6 and 9)

EVFILT_READ = -1
EVFILT_WRITE = -2
EVFILT_TIMER = -7
EVFILT_USER = -10
IMPLEMENTED_FILTERS = (EVFILT_READ, EVFILT_WRITE, EVFILT_TIMER, EVFILT_USER)
KNOWN_UNSUPPORTED_FILTERS = (-3, -4, -5, -6, -8, -9, -12, -15)

EV_ADD = 0x1
EV_DELETE = 0x2
EV_ENABLE = 0x4
EV_DISABLE = 0x8
EV_ONESHOT = 0x10
EV_CLEAR = 0x20
EV_RECEIPT = 0x40
EV_DISPATCH = 0x80
EV_UDATA_SPECIFIC = 0x100
EV_ERROR = 0x4000
EV_EOF = 0x8000
ACCEPTED_CHANGE_FLAGS = 0xFF
PERSISTENT_FLAGS = EV_ONESHOT | EV_CLEAR | EV_RECEIPT | EV_DISPATCH

NOTE_TRIGGER = 0x01000000
NOTE_FFLAGSMASK = 0x00FFFFFF
NOTE_FFCTRLMASK = 0xC0000000
NOTE_FFNOP = 0x00000000
NOTE_FFAND = 0x40000000
NOTE_FFOR = 0x80000000
NOTE_FFCOPY = 0xC0000000

NOTE_SECONDS = 0x1
NOTE_USECONDS = 0x2
NOTE_NSECONDS = 0x4
TIMER_UNIT_NS = {0: 1000000, NOTE_SECONDS: 1000000000,
                 NOTE_USECONDS: 1000, NOTE_NSECONDS: 1}

POLLIN = 0x1
POLLOUT = 0x4
POLLHUP = 0x10
POLLNVAL = 0x20
POLLRDNORM = 0x40
POLLWRNORM = 0x4

# Darwin errno numbers, used in the `data` field of EV_ERROR entries.
ERRNO = {"ENOENT": 2, "EBADF": 9, "ENOMEM": 12, "EINVAL": 22,
         "EMFILE": 24, "EPIPE": 32, "ENOTSUP": 45}

# Runner limits (section 9).
FIRST_FD = 3
LAST_FD = 15
PIPE_CAPACITY = 64
MAX_KQUEUES = 4
MAX_KNOTES = 16
MAX_WAITS = 4
MAX_POLL_FDS = 8

NS_PER_MS = 1000000

# Trace vocabulary (section 9).
FILTER_NAMES = {"read": EVFILT_READ, "write": EVFILT_WRITE, "timer": EVFILT_TIMER,
                "user": EVFILT_USER, "proc": -5, "vnode": -4}
FILTER_PRINT = {EVFILT_READ: "read", EVFILT_WRITE: "write",
                EVFILT_TIMER: "timer", EVFILT_USER: "user"}
FLAG_NAMES = {"add": EV_ADD, "delete": EV_DELETE, "enable": EV_ENABLE,
              "disable": EV_DISABLE, "oneshot": EV_ONESHOT, "clear": EV_CLEAR,
              "receipt": EV_RECEIPT, "dispatch": EV_DISPATCH,
              "udata_specific": EV_UDATA_SPECIFIC}
FLAG_PRINT_ORDER = (("oneshot", EV_ONESHOT), ("clear", EV_CLEAR),
                    ("receipt", EV_RECEIPT), ("dispatch", EV_DISPATCH),
                    ("error", EV_ERROR), ("eof", EV_EOF))
FFLAG_NAMES = {"trigger": NOTE_TRIGGER, "ffand": NOTE_FFAND, "ffor": NOTE_FFOR,
               "ffcopy": NOTE_FFCOPY, "seconds": NOTE_SECONDS,
               "useconds": NOTE_USECONDS, "nseconds": NOTE_NSECONDS,
               "absolute": 0x8}
POLL_NAMES = {"in": POLLIN, "rdnorm": POLLRDNORM, "out": POLLOUT,
              "hup": POLLHUP, "nval": POLLNVAL}
POLL_PRINT_ORDER = (("in", POLLIN), ("rdnorm", POLLRDNORM), ("out", POLLOUT),
                    ("hup", POLLHUP), ("nval", POLLNVAL))


class SysError(Exception):
    """A system call failure carrying a symbolic errno."""

    def __init__(self, errno_name):
        super().__init__(errno_name)
        self.name = errno_name


class TraceError(Exception):
    """A malformed trace line."""


# ---------------------------------------------------------------------------
# Descriptor table: pipes and kqueue descriptors


class Pipe:
    def __init__(self):
        self.buffered = 0
        self.read_open = True
        self.write_open = True
        self.read_fd = None
        self.write_fd = None


class OpenFile:
    """An open file. Identity is the Python object itself."""

    PIPE_READ = "pipe-read"
    PIPE_WRITE = "pipe-write"
    KQUEUE = "kqueue"

    def __init__(self, kind, pipe=None):
        self.kind = kind
        self.pipe = pipe
        self.kqueue = None  # set by the hub for kqueue descriptors


class DescriptorTable:
    """The process descriptor table and pipe state (sections 2 and 8)."""

    def __init__(self):
        self.files = {}  # fd -> OpenFile

    def _free_fds(self, count):
        free = [fd for fd in range(FIRST_FD, LAST_FD + 1) if fd not in self.files]
        if len(free) < count:
            raise SysError("EMFILE")
        return free[:count]

    def lookup(self, fd):
        return self.files.get(fd)

    def new_pipe(self):
        rfd, wfd = self._free_fds(2)
        pipe = Pipe()
        pipe.read_fd, pipe.write_fd = rfd, wfd
        self.files[rfd] = OpenFile(OpenFile.PIPE_READ, pipe)
        self.files[wfd] = OpenFile(OpenFile.PIPE_WRITE, pipe)
        return rfd, wfd

    def new_kqueue_fd(self):
        (fd,) = self._free_fds(1)
        f = OpenFile(OpenFile.KQUEUE)
        self.files[fd] = f
        return fd, f

    @staticmethod
    def side(f, filt):
        """Return (data, eof) of the direction, or None if the file lacks it."""
        if f.kind == OpenFile.PIPE_READ and filt == EVFILT_READ:
            return f.pipe.buffered, not f.pipe.write_open
        if f.kind == OpenFile.PIPE_WRITE and filt == EVFILT_WRITE:
            return PIPE_CAPACITY - f.pipe.buffered, not f.pipe.read_open
        return None

    @staticmethod
    def ready(data_eof):
        data, eof = data_eof
        return data > 0 or eof

    def write(self, fd, n):
        f = self.files.get(fd)
        if f is None or f.kind != OpenFile.PIPE_WRITE:
            raise SysError("EBADF")
        if not f.pipe.read_open:
            raise SysError("EPIPE")
        accepted = min(n, PIPE_CAPACITY - f.pipe.buffered)
        f.pipe.buffered += accepted
        return accepted, f.pipe.read_fd

    def read(self, fd, n):
        f = self.files.get(fd)
        if f is None or f.kind != OpenFile.PIPE_READ:
            raise SysError("EBADF")
        taken = min(n, f.pipe.buffered)
        f.pipe.buffered -= taken
        peer = f.pipe.write_fd if f.pipe.write_open else None
        return taken, peer

    def close(self, fd):
        """Release fd. Return (file, peer fd or None)."""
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
# Hub: kqueues, knotes, waits, clock


class Kqueue:
    def __init__(self, serial, fd, f):
        self.serial = serial
        self.fd = fd
        self.file = f
        self.alive = True
        self.queue = []  # active knotes in activation order


class Knote:
    def __init__(self, serial, kq, ident, filt, f):
        self.serial = serial
        self.kq = kq
        self.ident = ident
        self.filter = filt
        self.file = f  # attached open file, READ and WRITE only
        self.flags = 0
        self.udata = 0
        self.enabled = True
        self.active = False
        # TIMER
        self.period = 0
        self.deadline = 0
        self.expirations = 0
        # USER
        self.triggered = False
        self.saved_fflags = 0


class Wait:
    def __init__(self, name, op, seq, deadline):
        self.name = name
        self.op = op  # "kevent" or "poll"
        self.seq = seq
        self.deadline = deadline  # ns, or None for no deadline
        self.kq = None
        self.nevents = 0
        self.entries = []  # poll: list of (fd, events)


class Change:
    def __init__(self, filt, ident, flags, fflags, data, udata):
        self.filter = filt
        self.ident = ident
        self.flags = flags
        self.fflags = fflags
        self.data = data
        self.udata = udata


def user_fflags_op(saved, fflags):
    v = fflags & NOTE_FFLAGSMASK
    op = fflags & NOTE_FFCTRLMASK
    if op == NOTE_FFAND:
        return saved & v
    if op == NOTE_FFOR:
        return saved | v
    if op == NOTE_FFCOPY:
        return v
    return saved  # FFNOP


def timer_period(fflags, data):
    """Section 3, TIMER period. Returns period in ns or raises SysError."""
    if data < 0:
        raise SysError("EINVAL")
    units = fflags & (NOTE_SECONDS | NOTE_USECONDS | NOTE_NSECONDS)
    if units not in TIMER_UNIT_NS:
        raise SysError("EINVAL")
    if fflags & ~(NOTE_SECONDS | NOTE_USECONDS | NOTE_NSECONDS):
        raise SysError("ENOTSUP")
    return max(1, data * TIMER_UNIT_NS[units])


class Hub:
    """kqueues, knotes and blocked waits (sections 3 to 8)."""

    def __init__(self, fds):
        self.fds = fds
        self.now = 0  # ns
        self.kqueues = []  # live kqueues
        self.knotes = {}  # (kq serial, ident, filter) -> Knote, creation order
        self.waits = {}  # name -> Wait, blocked only
        self.serial = 0
        self.block_seq = 0
        self.woken = set()  # waits woken during the current operation
        self.stale_drops = 0
        self.rewaits = 0

    def _next_serial(self):
        self.serial += 1
        return self.serial

    # -- wakes --------------------------------------------------------------

    def take_woken(self):
        names = [w.name for w in sorted(self.woken, key=lambda w: w.seq)]
        self.woken = set()
        return names

    def _wake(self, w):
        if self.waits.get(w.name) is w:
            self.woken.add(w)

    def _wake_kqueue(self, kq):
        for w in list(self.waits.values()):
            if w.op == "kevent" and w.kq is kq:
                self._wake(w)

    def _wake_poll_fd(self, fd):
        for w in list(self.waits.values()):
            if w.op == "poll" and any(efd == fd for efd, _ in w.entries):
                self._wake(w)

    # -- knote queue --------------------------------------------------------

    def _activate(self, kn):
        # Activating an already active knote keeps its place (section 4).
        # MODEL CHOICE: every activation wakes the kqueue's waiters, even if
        # the knote was already active (a wake is only a hint, section 7).
        if not kn.active:
            kn.active = True
            kn.kq.queue.append(kn)
        self._wake_kqueue(kn.kq)

    def _deactivate(self, kn):
        if kn.active:
            kn.active = False
            kn.kq.queue.remove(kn)

    def _requeue_back(self, kn):
        kn.kq.queue.remove(kn)
        kn.kq.queue.append(kn)

    def _remove_knote(self, kn):
        self._deactivate(kn)
        del self.knotes[(kn.kq.serial, kn.ident, kn.filter)]

    def _fire_timer(self, kn):
        n = (self.now - kn.deadline) // kn.period + 1
        kn.expirations += n
        kn.deadline += n * kn.period
        self._activate(kn)

    def _activation_check(self, kn):
        if kn.filter == EVFILT_USER:
            if kn.triggered:
                self._activate(kn)
        elif kn.filter == EVFILT_TIMER:
            if kn.deadline <= self.now:
                self._fire_timer(kn)
            if kn.expirations > 0:
                self._activate(kn)
        else:
            side = DescriptorTable.side(kn.file, kn.filter)
            if side is not None and DescriptorTable.ready(side):
                self._activate(kn)

    # -- kqueue lifecycle ---------------------------------------------------

    def new_kqueue(self):
        # Section 9: no free descriptor or the kqueue limit both give EMFILE.
        if len(self.kqueues) >= MAX_KQUEUES:
            raise SysError("EMFILE")
        fd, f = self.fds.new_kqueue_fd()
        kq = Kqueue(self._next_serial(), fd, f)
        f.kqueue = kq
        self.kqueues.append(kq)
        return fd

    def _live_kqueue(self, fd):
        f = self.fds.lookup(fd)
        if f is None or f.kind != OpenFile.KQUEUE:
            return None
        return f.kqueue

    # -- kevent -------------------------------------------------------------

    def _apply_change(self, kq, ch):
        """Section 3.2 a-i. Raises SysError on failure."""
        filt, flags = ch.filter, ch.flags
        if filt not in IMPLEMENTED_FILTERS:
            raise SysError("ENOTSUP" if filt in KNOWN_UNSUPPORTED_FILTERS else "EINVAL")
        if flags & ~ACCEPTED_CHANGE_FLAGS:
            raise SysError("ENOTSUP")
        key = (kq.serial, ch.ident, filt)
        kn = self.knotes.get(key)
        if flags & EV_DELETE:
            if kn is None:
                raise SysError("ENOENT")
            self._remove_knote(kn)
            return
        f = None
        if filt in (EVFILT_READ, EVFILT_WRITE):
            if ch.fflags != 0:
                raise SysError("ENOTSUP")
            f = self.fds.lookup(ch.ident)
            if f is None:
                raise SysError("EBADF")
            if DescriptorTable.side(f, filt) is None:
                raise SysError("EINVAL")
        created = False
        if kn is None:
            if not flags & EV_ADD:
                raise SysError("ENOENT")
            if filt == EVFILT_TIMER:
                timer_period(ch.fflags, ch.data)
            if len(self.knotes) >= MAX_KNOTES:
                raise SysError("ENOMEM")
            kn = Knote(self._next_serial(), kq, ch.ident, filt, f)
            self.knotes[key] = kn
            created = True
        if (not created and not flags & (EV_ADD | EV_ENABLE | EV_DISABLE)
                and filt != EVFILT_USER):
            return
        if flags & EV_ADD:
            period = None
            if filt == EVFILT_TIMER:
                period = timer_period(ch.fflags, ch.data)  # before any update
            kn.flags = flags & PERSISTENT_FLAGS
            kn.udata = ch.udata
            if filt == EVFILT_TIMER:
                kn.period = period
                kn.deadline = self.now + period if ch.data != 0 else self.now
                kn.expirations = 0
                self._deactivate(kn)
            elif filt == EVFILT_USER:
                kn.saved_fflags = user_fflags_op(kn.saved_fflags, ch.fflags)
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

    def kevent(self, name, kqfd, nevents, timeout_ns, changes):
        """Returns ("done", events) or ("blocked", None); raises SysError."""
        kq = self._live_kqueue(kqfd)
        if kq is None:
            raise SysError("EBADF")
        out = []
        wrote_error_entry = False
        for ch in changes:
            err = None
            try:
                self._apply_change(kq, ch)
            except SysError as e:
                err = e.name
            if err is not None or ch.flags & EV_RECEIPT:
                if len(out) < nevents:
                    out.append((ch.ident, ch.filter, EV_ERROR, 0,
                                ERRNO[err] if err else 0, ch.udata))
                    wrote_error_entry = True
                elif err is not None:
                    raise SysError(err)
        if wrote_error_entry or nevents == 0:
            return "done", out
        out = self._collect(kq, nevents)
        if out or timeout_ns == 0:
            return "done", out
        w = self._block(name, "kevent", timeout_ns)
        w.kq, w.nevents = kq, nevents
        return "blocked", None

    def _collect(self, kq, nevents):
        """Section 4."""
        out = []
        for kn in list(kq.queue):  # only knotes active when collect began
            if len(out) >= nevents:
                break
            if not kn.active or self.knotes.get((kq.serial, kn.ident, kn.filter)) is not kn:
                continue
            if kn.filter in (EVFILT_READ, EVFILT_WRITE):
                if self.fds.lookup(kn.ident) is not kn.file:
                    self.stale_drops += 1
                    self._remove_knote(kn)
                    continue
                side = DescriptorTable.side(kn.file, kn.filter)
                if not DescriptorTable.ready(side):
                    self._deactivate(kn)
                    continue
                data, eof = side
                out.append((kn.ident, kn.filter, kn.flags | (EV_EOF if eof else 0),
                            0, data, kn.udata))
                if kn.flags & EV_CLEAR:
                    self._deactivate(kn)
                else:
                    self._requeue_back(kn)
            elif kn.filter == EVFILT_TIMER:
                out.append((kn.ident, kn.filter, kn.flags, 0, kn.expirations, kn.udata))
                kn.expirations = 0
                self._deactivate(kn)
            else:  # USER
                # MODEL CHOICE: USER events report data 0 (section 4 is silent).
                out.append((kn.ident, kn.filter, kn.flags, kn.saved_fflags, 0, kn.udata))
                if kn.flags & EV_CLEAR:
                    kn.triggered = False
                    kn.saved_fflags = 0
                    self._deactivate(kn)
                else:
                    self._requeue_back(kn)
            if kn.flags & EV_ONESHOT:
                self._remove_knote(kn)
            elif kn.flags & EV_DISPATCH:
                kn.enabled = False
                self._deactivate(kn)
        return out

    # -- poll ---------------------------------------------------------------

    def _scan(self, entries):
        revents = []
        count = 0
        for fd, events in entries:
            if fd < 0:
                revents.append(0)
                continue
            f = self.fds.lookup(fd)
            r = 0
            if f is None:
                r = POLLNVAL
            else:
                rside = DescriptorTable.side(f, EVFILT_READ)
                if rside is not None:
                    if rside[0] > 0:
                        r |= events & (POLLIN | POLLRDNORM)
                    if rside[1]:
                        r |= POLLHUP
                wside = DescriptorTable.side(f, EVFILT_WRITE)
                if wside is not None:
                    if wside[1]:
                        r |= POLLHUP
                    elif wside[0] > 0:
                        r |= events & (POLLOUT | POLLWRNORM)
            revents.append(r)
            if r:
                count += 1
        return count, revents

    def poll(self, name, timeout_ns, entries):
        """Returns ("done", (count, revents)) or ("blocked", None)."""
        if len(entries) > MAX_POLL_FDS:
            raise SysError("EINVAL")
        count, revents = self._scan(entries)
        if count > 0 or timeout_ns == 0:
            return "done", (count, revents)
        w = self._block(name, "poll", timeout_ns)
        w.entries = list(entries)
        return "blocked", None

    # -- waits --------------------------------------------------------------

    def _block(self, name, op, timeout_ns):
        if len(self.waits) >= MAX_WAITS:
            raise SysError("ENOMEM")
        self.block_seq += 1
        deadline = None if timeout_ns is None else self.now + timeout_ns
        w = Wait(name, op, self.block_seq, deadline)
        self.waits[name] = w
        return w

    def is_blocked(self, name):
        return name in self.waits

    def resume(self, name):
        """Section 7. Returns (op, status, payload); raises KeyError if not blocked."""
        w = self.waits[name]
        if w.op == "kevent":
            if not w.kq.alive:
                del self.waits[name]
                return w.op, "err", "EBADF"
            out = self._collect(w.kq, w.nevents)
            result = out
            finished = bool(out)
        else:
            count, revents = self._scan(w.entries)
            result = (count, revents)
            finished = count > 0
        if finished or (w.deadline is not None and w.deadline <= self.now):
            del self.waits[name]
            return w.op, "done", result
        self.rewaits += 1
        return w.op, "blocked", None

    def cancel(self, name):
        return self.waits.pop(name, None) is not None

    # -- time ---------------------------------------------------------------

    def set_clock(self, ns):
        self.now = ns
        # Section 5.1: fire in deadline order, ties by knote creation order.
        due = [kn for kn in self.knotes.values()
               if kn.filter == EVFILT_TIMER and kn.enabled and kn.deadline <= ns]
        for kn in sorted(due, key=lambda k: (k.deadline, k.serial)):
            self._fire_timer(kn)
        for w in list(self.waits.values()):
            if w.deadline is not None and w.deadline <= ns:
                self._wake(w)

    # -- descriptors (section 8) --------------------------------------------

    def close_hook(self, fd, f):
        for kn in list(self.knotes.values()):
            if kn.ident == fd and kn.filter in (EVFILT_READ, EVFILT_WRITE):
                self._remove_knote(kn)
        if f.kind == OpenFile.KQUEUE:
            kq = f.kqueue
            for kn in list(self.knotes.values()):
                if kn.kq is kq:
                    self._remove_knote(kn)
            kq.alive = False
            self.kqueues.remove(kq)
            self._wake_kqueue(kq)
        self._wake_poll_fd(fd)

    def readiness_change(self, fd):
        f = self.fds.lookup(fd)
        for kn in list(self.knotes.values()):
            if (kn.ident == fd and kn.filter in (EVFILT_READ, EVFILT_WRITE)
                    and kn.file is f and kn.enabled):
                if DescriptorTable.ready(DescriptorTable.side(f, kn.filter)):
                    self._activate(kn)
        self._wake_poll_fd(fd)

    # -- invariants ---------------------------------------------------------

    def check(self):
        problems = []
        if self.stale_drops:
            problems.append("stale_drops=%d" % self.stale_drops)
        for kn in self.knotes.values():
            if not kn.kq.alive:
                problems.append("knote on dead kqueue")
            if kn.filter in (EVFILT_READ, EVFILT_WRITE) and self.fds.lookup(kn.ident) is not kn.file:
                problems.append("stale knote %d" % kn.ident)
            if kn.active and not kn.enabled:
                problems.append("active but disabled")
            if kn.active != (kn in kn.kq.queue):
                problems.append("queue mismatch")
            if kn.filter == EVFILT_TIMER and kn.active and kn.expirations == 0:
                problems.append("timer active without expirations")
        if len(self.knotes) > MAX_KNOTES or len(self.waits) > MAX_WAITS:
            problems.append("limit exceeded")
        return problems


# ---------------------------------------------------------------------------
# Trace parser and printer


def parse_int(tok, what):
    try:
        if not tok or tok.strip() != tok:
            raise ValueError
        return int(tok, 10)
    except ValueError:
        raise TraceError("bad %s %r" % (what, tok))


def parse_nonneg(tok, what):
    v = parse_int(tok, what)
    if v < 0:
        raise TraceError("negative %s %r" % (what, tok))
    return v


def parse_names(tok, table, what, allow_hex=False):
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


def parse_timeout(tok):
    if tok == "inf":
        return None
    return parse_nonneg(tok, "timeout") * NS_PER_MS


def parse_change(tok):
    fields = tok.split(",")
    if len(fields) != 6:
        raise TraceError("change needs 6 fields: %r" % tok)
    f, ident, flags, fflags, data, udata = fields
    filt = FILTER_NAMES[f] if f in FILTER_NAMES else parse_int(f, "filter")
    return Change(filt, parse_int(ident, "ident"),
                  parse_names(flags, FLAG_NAMES, "flags"),
                  parse_names(fflags, FFLAG_NAMES, "fflags", allow_hex=True),
                  parse_int(data, "data"), parse_int(udata, "udata"))


def parse_poll_entry(tok):
    fd, sep, events = tok.partition(":")
    if not sep:
        raise TraceError("poll entry needs fd:events: %r" % tok)
    return parse_int(fd, "fd"), parse_names(events, POLL_NAMES, "events")


def fmt_filter(filt):
    return FILTER_PRINT.get(filt, str(filt))


def fmt_bits(value, order):
    names = [n for n, bit in order if value & bit]
    return "|".join(names) if names else "0"


class TraceRunner:
    """Replays one trace file and returns its output lines (section 9)."""

    def __init__(self):
        self.fds = DescriptorTable()
        self.hub = Hub(self.fds)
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
        op, args = tok[0], tok[1:]
        handler = getattr(self, "op_" + op, None)
        if handler is None:
            raise TraceError("unknown operation %r" % op)
        lines = handler(args)
        woken = self.hub.take_woken()
        if woken:
            lines.append("wake " + " ".join(woken))
        return lines

    @staticmethod
    def _nargs(args, n, usage):
        if len(args) != n:
            raise TraceError("usage: " + usage)

    def _check_new_name(self, name):
        if self.hub.is_blocked(name):
            raise TraceError("name %r is still blocked" % name)

    # -- printers -----------------------------------------------------------

    @staticmethod
    def _kevent_result(name, events):
        lines = ["kevent %s = %d" % (name, len(events))]
        for ident, filt, flags, fflags, data, udata in events:
            lines.append("  ev %d %s %s 0x%x %d %d" % (
                ident, fmt_filter(filt), fmt_bits(flags, FLAG_PRINT_ORDER),
                fflags, data, udata))
        return lines

    @staticmethod
    def _poll_result(name, entries, count, revents):
        lines = ["poll %s = %d" % (name, count)]
        for (fd, _), r in zip(entries, revents):
            lines.append("  pfd %d %s" % (fd, fmt_bits(r, POLL_PRINT_ORDER)))
        return lines

    # -- operations ---------------------------------------------------------

    def op_pipe(self, args):
        self._nargs(args, 0, "pipe")
        try:
            r, w = self.fds.new_pipe()
        except SysError as e:
            return ["pipe err " + e.name]
        return ["pipe %d %d" % (r, w)]

    def op_write(self, args):
        self._nargs(args, 2, "write <fd> <n>")
        fd, n = parse_int(args[0], "fd"), parse_nonneg(args[1], "count")
        try:
            accepted, rfd = self.fds.write(fd, n)
        except SysError as e:
            return ["write %d err %s" % (fd, e.name)]
        self.hub.readiness_change(rfd)
        return ["write %d %d" % (fd, accepted)]

    def op_read(self, args):
        self._nargs(args, 2, "read <fd> <n>")
        fd, n = parse_int(args[0], "fd"), parse_nonneg(args[1], "count")
        try:
            taken, wfd = self.fds.read(fd, n)
        except SysError as e:
            return ["read %d err %s" % (fd, e.name)]
        if wfd is not None:
            self.hub.readiness_change(wfd)
        return ["read %d %d" % (fd, taken)]

    def op_close(self, args):
        self._nargs(args, 1, "close <fd>")
        fd = parse_int(args[0], "fd")
        try:
            f, peer = self.fds.close(fd)
        except SysError as e:
            return ["close %d err %s" % (fd, e.name)]
        self.hub.close_hook(fd, f)
        if peer is not None:
            self.hub.readiness_change(peer)
        return ["close %d ok" % fd]

    def op_kqueue(self, args):
        self._nargs(args, 0, "kqueue")
        try:
            fd = self.hub.new_kqueue()
        except SysError as e:
            return ["kqueue err " + e.name]
        return ["kqueue %d" % fd]

    def op_kevent(self, args):
        if len(args) < 4:
            raise TraceError("usage: kevent <name> <kq> <nevents> <timeout> [change...]")
        name = args[0]
        self._check_new_name(name)
        kq = parse_int(args[1], "kq")
        nevents = parse_nonneg(args[2], "nevents")
        timeout = parse_timeout(args[3])
        changes = [parse_change(c) for c in args[4:]]
        try:
            status, events = self.hub.kevent(name, kq, nevents, timeout, changes)
        except SysError as e:
            return ["kevent %s err %s" % (name, e.name)]
        if status == "blocked":
            return ["kevent %s blocked" % name]
        return self._kevent_result(name, events)

    def op_poll(self, args):
        if len(args) < 2:
            raise TraceError("usage: poll <name> <timeout> [fd:events...]")
        name = args[0]
        self._check_new_name(name)
        timeout = parse_timeout(args[1])
        entries = [parse_poll_entry(e) for e in args[2:]]
        try:
            status, res = self.hub.poll(name, timeout, entries)
        except SysError as e:
            return ["poll %s err %s" % (name, e.name)]
        if status == "blocked":
            return ["poll %s blocked" % name]
        return self._poll_result(name, entries, *res)

    def op_resume(self, args):
        self._nargs(args, 1, "resume <name>")
        name = args[0]
        if not self.hub.is_blocked(name):
            return ["resume %s err ENOWAIT" % name]
        entries = self.hub.waits[name].entries
        op, status, payload = self.hub.resume(name)
        if status == "err":
            return ["%s %s err %s" % (op, name, payload)]
        if status == "blocked":
            return ["%s %s blocked" % (op, name)]
        if op == "kevent":
            return self._kevent_result(name, payload)
        return self._poll_result(name, entries, *payload)

    def op_cancel(self, args):
        self._nargs(args, 1, "cancel <name>")
        live = self.hub.cancel(args[0])
        return ["cancel %s %s" % (args[0], "live" if live else "dead")]

    def op_clock(self, args):
        self._nargs(args, 1, "clock <ms>")
        ms = parse_nonneg(args[0], "clock")
        if ms < self.clock_ms:
            raise TraceError("clock goes backwards (%d < %d)" % (ms, self.clock_ms))
        self.clock_ms = ms
        self.hub.set_clock(ms * NS_PER_MS)
        return []

    def op_check(self, args):
        self._nargs(args, 0, "check")
        problems = self.hub.check()
        counts = "kqueues=%d knotes=%d waits=%d" % (
            len(self.hub.kqueues), len(self.hub.knotes), len(self.hub.waits))
        if problems:
            # Section 9: `check fail` followed by free text.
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
            sys.stdout.flush()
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
