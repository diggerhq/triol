//! The terminal line discipline: input processing, canonical editing, echo, signal
//! characters, flow control, output processing and `VMIN`/`VTIME` reads.
//!
//! Behaviour follows the BSD `ttyinput`/`ttyoutput`/`ttread` model that Darwin uses, written
//! from the documented semantics (termios(4), stty(1)) and the listed divergences in
//! README.md. A `Ldisc` knows nothing about processes: signal characters come back as a
//! [`Sig`] for the owner to deliver to the terminal's foreground process group.

use crate::consts::*;
use crate::queue::Ring;
use crate::termios::Termios;

/// Input queue size (`TTYHOG`, also `MAX_INPUT` and `MAX_CANON` on Darwin).
pub const TTYHOG: usize = 1024;
/// Output queue size.
pub const OUTQ: usize = 4096;

/// A queued input byte; `QUOTE` marks a byte taken literally after `VLNEXT`, so it never
/// acts as a delimiter or `VEOF`.
const QUOTE: u16 = 0x100;

/// A signal the discipline raised for the foreground process group.
pub type Sig = u8;

/// Result of a read attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// `n` bytes were copied (0 is end of file in canonical mode or an expired `VTIME`).
    Done(usize),
    /// Nothing can be returned yet. Wake at `until` (deciseconds, the caller's clock) if
    /// no input arrives first.
    Block { until: Option<u64> },
}

#[derive(Clone, Debug)]
pub struct Ldisc {
    pub t: Termios,
    /// Canonical: the line being edited. Non-canonical: all readable input.
    rawq: Ring<u16, TTYHOG>,
    /// Canonical: completed lines, delimiter included (`VEOF` kept, dropped by read).
    canq: Ring<u16, TTYHOG>,
    outq: Ring<u8, OUTQ>,
    /// `VLNEXT` seen: the next byte is literal.
    lnext: bool,
    /// Output stopped by `VSTOP` (or TIOCSTOP).
    pub stopped: bool,
    /// Output column, for tab erase and `ONOCR`.
    col: usize,
    /// Bytes of the current line echoed since the last unrelated output (BSD `t_rocount`).
    rocount: usize,
    /// Column where that echo began.
    rocol: usize,
    /// `VTIME` timer start for non-canonical reads, in the caller's deciseconds.
    timer: Option<u64>,
    /// Time of the last input byte.
    last_rx: u64,
}

impl Default for Ldisc {
    fn default() -> Self {
        Self::new()
    }
}

fn is_blank(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}
fn is_word(c: u16) -> bool {
    let c = (c & 0xff) as u8;
    c.is_ascii_alphanumeric() || c == b'_'
}

impl Ldisc {
    pub fn new() -> Self {
        Ldisc {
            t: Termios::TTYDEF,
            rawq: Ring::new(),
            canq: Ring::new(),
            outq: Ring::new(),
            lnext: false,
            stopped: false,
            col: 0,
            rocount: 0,
            rocol: 0,
            timer: None,
            last_rx: 0,
        }
    }

    // ---------------------------------------------------------------- queues

    /// Bytes a read could return now (FIONREAD).
    pub fn readable(&self) -> usize {
        if self.t.has_l(ICANON) {
            self.canq.len()
        } else {
            self.rawq.len()
        }
    }
    /// Bytes waiting to go to the device (TIOCOUTQ).
    pub fn outq_len(&self) -> usize {
        self.outq.len()
    }
    pub fn out_space(&self) -> usize {
        self.outq.space()
    }
    /// Flushes input (`FREAD`) and/or output (`FWRITE`) queues.
    pub fn flush(&mut self, which: i32) {
        if which & FREAD != 0 {
            self.rawq.clear();
            self.canq.clear();
            self.lnext = false;
            self.rocount = 0;
            self.timer = None;
        }
        if which & FWRITE != 0 {
            self.outq.clear();
            self.stopped = false;
        }
    }
    /// Hands up to `out.len()` queued output bytes to the device driver, unless stopped.
    pub fn take_output(&mut self, out: &mut [u8]) -> usize {
        if self.stopped {
            return 0;
        }
        let mut n = 0;
        while n < out.len() {
            match self.outq.pop() {
                Some(c) => {
                    out[n] = c;
                    n += 1;
                }
                None => break,
            }
        }
        n
    }

    /// Changes attributes (tcsetattr). `TCSAFLUSH` flushes input first; leaving canonical
    /// mode makes the partial line readable and entering it turns pending input into the
    /// line being edited, as BSD does.
    pub fn set_attr(&mut self, new: &Termios, flush_input: bool, soft: bool) {
        if flush_input {
            self.flush(FREAD);
        }
        let was_canon = self.t.has_l(ICANON);
        let mut n = *new;
        if soft {
            n.cflag = self.t.cflag;
            n.ispeed = self.t.ispeed;
            n.ospeed = self.t.ospeed;
        }
        // Userland cannot set PENDIN/EXTPROC state bits in a way we model; keep FLUSHO ours.
        n.lflag = (n.lflag & !FLUSHO) | (self.t.lflag & FLUSHO);
        let now_canon = n.lflag & ICANON != 0;
        if was_canon && !now_canon {
            // Completed lines first, then the partial line, all readable raw.
            while let Some(c) = self.rawq.pop() {
                self.canq.push(c);
            }
            core::mem::swap(&mut self.rawq, &mut self.canq);
        } else if !was_canon && now_canon {
            // Pending raw input is reprocessed as canonical input (BSD PENDIN), without
            // echo: delimiters in it complete lines, the rest starts the edited line.
            let mut tmp: Ring<u16, TTYHOG> = Ring::new();
            core::mem::swap(&mut tmp, &mut self.rawq);
            while let Some(x) = tmp.pop() {
                self.rawq.push(x);
                let b = x as u8;
                let brk = x & QUOTE == 0
                    && (b == b'\n' || n.is_cc(VEOF, b) || n.is_cc(VEOL, b) || n.is_cc(VEOL2, b));
                if brk {
                    while let Some(y) = self.rawq.pop() {
                        self.canq.push(y);
                    }
                }
            }
            self.rocount = 0;
        }
        self.timer = None;
        self.t = n;
    }

    // ---------------------------------------------------------------- output

    /// Output processing for one byte (`ttyoutput`). False when the queue is full.
    pub fn output(&mut self, c: u8) -> bool {
        if self.t.has_l(FLUSHO) {
            return true;
        }
        if !self.t.has_o(OPOST) {
            return self.outq.push(c);
        }
        if c == b'\t' && self.t.has_o(OXTABS) {
            let n = 8 - (self.col & 7);
            if self.outq.space() < n {
                return false;
            }
            for _ in 0..n {
                self.outq.push(b' ');
            }
            self.col += n;
            return true;
        }
        if c == 0x04 && self.t.has_o(ONOEOT) {
            return true;
        }
        let mut c = c;
        if c == b'\n' && self.t.has_o(ONLCR) {
            if self.outq.space() < 2 {
                return false;
            }
            self.outq.push(b'\r');
            self.outq.push(b'\n');
            self.col = 0;
            return true;
        }
        if c == b'\r' {
            if self.t.has_o(OCRNL) {
                c = b'\n';
            } else if self.t.has_o(ONOCR) && self.col == 0 {
                return true;
            }
        }
        if !self.outq.push(c) {
            return false;
        }
        match c {
            b'\n' => {
                if self.t.has_o(ONLRET | OCRNL) {
                    self.col = 0;
                }
            }
            b'\r' => self.col = 0,
            b'\t' => self.col = (self.col | 7) + 1,
            0x08 => self.col = self.col.saturating_sub(1),
            0x20..=0x7e => self.col += 1,
            _ => {}
        }
        true
    }

    /// A write(2) through the discipline. Returns bytes accepted; each byte's full
    /// expansion is queued or none of it is. Resets the echo bookkeeping like `ttwrite`.
    pub fn write(&mut self, src: &[u8]) -> usize {
        let mut n = 0;
        for &c in src {
            // Worst case expansion is a tab to 8 spaces.
            if self.outq.space() < 8 && !self.t.has_l(FLUSHO) {
                break;
            }
            self.output(c);
            n += 1;
        }
        if n > 0 {
            self.rocount = 0;
        }
        n
    }

    // ---------------------------------------------------------------- echo

    fn echo(&mut self, c: u16) {
        let lf = self.t.lflag;
        let b = (c & 0xff) as u8;
        if lf & ECHO == 0 && !(b == b'\n' && lf & ECHONL != 0) {
            return;
        }
        if lf & EXTPROC != 0 {
            return;
        }
        if lf & ECHOCTL != 0 && ((b <= 0x1f && b != b'\t' && b != b'\n') || b == 0x7f) {
            self.output(b'^');
            self.output(if b == 0x7f { b'?' } else { b + b'@' });
        } else {
            self.output(b);
        }
    }

    fn rubo(&mut self, n: usize) {
        for _ in 0..n {
            self.output(0x08);
            self.output(b' ');
            self.output(0x08);
        }
    }

    /// Visually erases `c`, the byte just removed from the line (`ttyrub`).
    fn rub(&mut self, c: u16) {
        let lf = self.t.lflag;
        if lf & ECHO == 0 || lf & EXTPROC != 0 {
            return;
        }
        self.t.lflag &= !FLUSHO;
        if lf & ECHOE != 0 {
            if self.rocount == 0 {
                self.retype();
                return;
            }
            let b = (c & 0xff) as u8;
            if c & QUOTE != 0 && (b == b'\t' || b == b'\n') {
                self.rubo(2);
            } else if b == b'\t' {
                // Back up to the column the tab started from.
                let mut col = self.rocol;
                for i in 0..self.rawq.len() {
                    let x = self.rawq.get(i).unwrap_or(0);
                    let xb = (x & 0xff) as u8;
                    col = match xb {
                        b'\t' => (col | 7) + 1,
                        _ if xb < 0x20 || xb == 0x7f => {
                            if lf & ECHOCTL != 0 {
                                col + 2
                            } else {
                                col
                            }
                        }
                        _ => col + 1,
                    };
                }
                let back = self.col.saturating_sub(col);
                for _ in 0..back {
                    self.output(0x08);
                }
                self.col = col;
            } else if b < 0x20 || b == 0x7f {
                if lf & ECHOCTL != 0 {
                    self.rubo(2);
                }
            } else {
                self.rubo(1);
            }
        } else if lf & ECHOPRT != 0 {
            self.output(b'\\');
            self.echo(c);
        } else {
            let e = self.t.cc[VERASE];
            self.echo(e as u16);
        }
        self.rocount = self.rocount.saturating_sub(1);
    }

    /// Reprints the pending input (`ttyretype`).
    fn retype(&mut self) {
        let r = self.t.cc[VREPRINT];
        if r != VDISABLE {
            self.echo(r as u16);
        }
        self.output(b'\n');
        for i in 0..self.canq.len() {
            let c = self.canq.get(i).unwrap_or(0);
            self.echo(c);
        }
        for i in 0..self.rawq.len() {
            let c = self.rawq.get(i).unwrap_or(0);
            self.echo(c);
        }
        self.rocount = self.rawq.len();
        self.rocol = 0;
    }

    // ---------------------------------------------------------------- input

    /// Processes one received byte at time `now` (`ttyinput`). Returns a signal to send to
    /// the foreground process group, if the byte raised one.
    pub fn input(&mut self, c: u8, now: u64) -> Option<Sig> {
        let t = self.t;
        let lf = t.lflag;
        let iflag = t.iflag;
        if t.cflag & CREAD == 0 {
            return None;
        }
        self.last_rx = now;
        let mut c = c as u16;
        if iflag & ISTRIP != 0 {
            c &= 0x7f;
        }
        let b = c as u8;

        let quoted = core::mem::take(&mut self.lnext);
        if quoted {
            c |= QUOTE;
        } else {
            if lf & IEXTEN != 0 {
                if t.is_cc(VLNEXT, b) {
                    if lf & ECHO != 0 {
                        if lf & ECHOE != 0 {
                            self.output(b'^');
                            self.output(0x08);
                        } else {
                            self.echo(c);
                        }
                    }
                    self.lnext = true;
                    return None;
                }
                if t.is_cc(VDISCARD, b) {
                    if lf & FLUSHO != 0 {
                        self.t.lflag &= !FLUSHO;
                    } else {
                        self.outq.clear();
                        self.echo(c);
                        self.t.lflag |= FLUSHO;
                    }
                    return None;
                }
            }
            if lf & ISIG != 0 {
                let sig = if t.is_cc(VINTR, b) {
                    Some(SIGINT)
                } else if t.is_cc(VQUIT, b) {
                    Some(SIGQUIT)
                } else if t.is_cc(VSUSP, b) {
                    Some(SIGTSTP)
                } else {
                    None
                };
                if let Some(sig) = sig {
                    if lf & NOFLSH == 0 {
                        self.flush(if sig == SIGTSTP {
                            FREAD
                        } else {
                            FREAD | FWRITE
                        });
                    }
                    self.echo(c);
                    return Some(sig);
                }
            }
            if iflag & IXON != 0 {
                if t.is_cc(VSTOP, b) {
                    if !self.stopped {
                        self.stopped = true;
                        return None;
                    }
                    if !t.is_cc(VSTART, b) {
                        return None;
                    }
                }
                if t.is_cc(VSTART, b) {
                    self.stopped = false;
                    return None;
                }
            }
        }
        if self.stopped && iflag & IXANY != 0 && iflag & IXON != 0 {
            self.stopped = false;
        }
        if !quoted {
            if b == b'\r' {
                if iflag & IGNCR != 0 {
                    return None;
                }
                if iflag & ICRNL != 0 {
                    c = b'\n' as u16;
                }
            } else if b == b'\n' && iflag & INLCR != 0 {
                c = b'\r' as u16;
            }
        }
        let b = c as u8;

        if lf & ICANON != 0 && !quoted {
            if t.is_cc(VERASE, b) {
                if iflag & IUTF8 != 0 {
                    // Remove a whole UTF-8 sequence: continuation bytes, then its lead.
                    while let Some(x) = self.rawq.unpush() {
                        if x & QUOTE != 0 || (x as u8) & 0xc0 != 0x80 || self.rawq.is_empty() {
                            self.rub(x);
                            break;
                        }
                    }
                } else if let Some(x) = self.rawq.unpush() {
                    self.rub(x);
                }
                return None;
            }
            if t.is_cc(VKILL, b) {
                if lf & ECHOKE != 0 && self.rawq.len() == self.rocount && lf & ECHOPRT == 0 {
                    while let Some(x) = self.rawq.unpush() {
                        self.rub(x);
                    }
                } else {
                    self.echo(c);
                    if lf & (ECHOK | ECHOKE) != 0 {
                        self.echo(b'\n' as u16);
                    }
                    self.rawq.clear();
                    self.rocount = 0;
                }
                return None;
            }
            if lf & IEXTEN != 0 {
                if t.is_cc(VWERASE, b) {
                    self.werase();
                    return None;
                }
                if t.is_cc(VREPRINT, b) {
                    self.retype();
                    return None;
                }
                if t.is_cc(VSTATUS, b) {
                    // Darwin also prints a kernel "load:" line unless NOKERNINFO; Tirol
                    // does not (README, divergences).
                    return if lf & ISIG != 0 { Some(SIGINFO) } else { None };
                }
            }
        }

        // Overflow: Darwin rings the bell (IMAXBEL) or flushes, and drops the byte.
        if self.rawq.len() + self.canq.len() >= TTYHOG - 3
            && (lf & ICANON == 0 || self.canq.is_empty())
        {
            if iflag & IMAXBEL != 0 {
                self.output(0x07);
            } else {
                self.flush(FREAD);
            }
            return None;
        }
        if self.rawq.space() == 0 || (lf & ICANON != 0 && self.canq.space() <= self.rawq.len()) {
            if iflag & IMAXBEL != 0 {
                self.output(0x07);
            }
            return None;
        }
        self.rawq.push(c);

        if lf & ICANON != 0 {
            let brk = !quoted
                && (b == b'\n' || t.is_cc(VEOF, b) || t.is_cc(VEOL, b) || t.is_cc(VEOL2, b));
            if brk {
                self.rocount = 0;
                while let Some(x) = self.rawq.pop() {
                    self.canq.push(x);
                }
            } else {
                if self.rocount == 0 {
                    self.rocol = self.col;
                }
                self.rocount += 1;
            }
            let before = self.col;
            self.echo(c);
            if !quoted && t.is_cc(VEOF, b) && lf & ECHO != 0 {
                // Place the cursor back over the '^' of "^D".
                let back = (self.col - before.min(self.col)).min(2);
                for _ in 0..back {
                    self.output(0x08);
                }
            }
        } else {
            self.echo(c);
        }
        None
    }

    fn werase(&mut self) {
        let alt = self.t.has_l(ALTWERASE);
        let c;
        loop {
            match self.rawq.unpush() {
                None => return,
                Some(x) if is_blank(x) => self.rub(x),
                Some(x) => {
                    c = x;
                    break;
                }
            }
        }
        self.rub(c);
        let kind = is_word(c);
        loop {
            match self.rawq.unpush() {
                None => return,
                Some(x) => {
                    if is_blank(x) || (alt && is_word(x) != kind) {
                        self.rawq.push(x);
                        return;
                    }
                    self.rub(x);
                }
            }
        }
    }

    // ---------------------------------------------------------------- read

    /// A read(2) of up to `buf.len()` bytes at time `now` (deciseconds).
    pub fn read(&mut self, buf: &mut [u8], now: u64) -> Read {
        if buf.is_empty() {
            return Read::Done(0);
        }
        if self.t.has_l(ICANON) {
            if self.canq.is_empty() {
                return Read::Block { until: None };
            }
            let mut n = 0;
            while n < buf.len() {
                let Some(x) = self.canq.pop() else { break };
                let b = x as u8;
                let q = x & QUOTE != 0;
                if !q && self.t.is_cc(VEOF, b) {
                    break;
                }
                buf[n] = b;
                n += 1;
                if !q && (b == b'\n' || self.t.is_cc(VEOL, b) || self.t.is_cc(VEOL2, b)) {
                    break;
                }
            }
            return Read::Done(n);
        }
        let min = self.t.cc[VMIN] as usize;
        let time = self.t.cc[VTIME] as u64;
        let have = self.rawq.len();
        let want = min.min(buf.len());
        let ready = if min == 0 {
            if time == 0 || have > 0 {
                true
            } else {
                let start = *self.timer.get_or_insert(now);
                if now >= start + time {
                    self.timer = None;
                    return Read::Done(0);
                }
                return Read::Block {
                    until: Some(start + time),
                };
            }
        } else if have >= want {
            true
        } else if time > 0 && have > 0 {
            // Inter-byte timer, restarted by each byte.
            if now >= self.last_rx + time {
                true
            } else {
                return Read::Block {
                    until: Some(self.last_rx + time),
                };
            }
        } else {
            return Read::Block { until: None };
        };
        debug_assert!(ready);
        self.timer = None;
        let mut n = 0;
        while n < buf.len() {
            let Some(x) = self.rawq.pop() else { break };
            buf[n] = x as u8;
            n += 1;
        }
        Read::Done(n)
    }

    /// Pushes a byte into the input as if typed (TIOCSTI).
    pub fn simulate(&mut self, c: u8, now: u64) -> Option<Sig> {
        self.input(c, now)
    }
}
