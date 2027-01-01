//! Replays the frozen scenario `vectors/ops.txt` on Tirol's VFS and compares every result line
//! with the reference Mac capture `vectors/darwin.out`.
//!
//! - An op listed in `vectors/divergences.txt` must produce exactly the Tirol line given there,
//!   and that line must differ from Darwin's (a divergence that disappears is also a failure).
//! - A `host-skip` op (no host result: it would leave the case directory) must produce exactly
//!   the line in `vectors/escape.expect`.
//! - Every other op must match Darwin byte for byte.

use std::collections::{BTreeMap, HashMap};
use std::fs;

use tirol_vfs::consts::*;
use tirol_vfs::{Error, Proc, Stat, Vfs};

const FIRST_FREE_FD: i32 = 3; // fds 0-2 are the console streams

fn unescape(tok: &str) -> Vec<u8> {
    if tok == "\"\"" {
        return Vec::new();
    }
    let raw = tok.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i..].starts_with(b"\\x") {
            let h = std::str::from_utf8(&raw[i + 2..i + 4]).unwrap();
            out.push(u8::from_str_radix(h, 16).unwrap());
            i += 4;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

fn esc(b: &[u8]) -> String {
    if b.is_empty() {
        return "\"\"".into();
    }
    b.iter()
        .map(|&c| {
            if (0x21..0x7f).contains(&c) && c != b'\\' {
                (c as char).to_string()
            } else {
                format!("\\x{c:02x}")
            }
        })
        .collect()
}

fn num(tok: &str) -> i64 {
    if let Some(o) = tok.strip_prefix("0o") {
        i64::from_str_radix(o, 8).unwrap()
    } else if let Some(x) = tok.strip_prefix("0x") {
        i64::from_str_radix(x, 16).unwrap()
    } else {
        tok.parse().unwrap()
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn flags(tok: &str) -> u32 {
    tok.split('|')
        .map(|f| match f {
            "O_RDONLY" => O_RDONLY,
            "O_WRONLY" => O_WRONLY,
            "O_RDWR" => O_RDWR,
            "O_APPEND" => O_APPEND,
            "O_CREAT" => O_CREAT,
            "O_TRUNC" => O_TRUNC,
            "O_EXCL" => O_EXCL,
            "O_NOFOLLOW" => O_NOFOLLOW,
            "O_DIRECTORY" => O_DIRECTORY,
            "O_SYMLINK" => O_SYMLINK,
            "O_CLOEXEC" => O_CLOEXEC,
            other => panic!("flag {other} not in the scenario vocabulary"),
        })
        .fold(0, |a, b| a | b)
}

struct Replay {
    vfs: Box<Vfs>,
    p: Proc,
    fds: HashMap<String, i32>,
    inos: HashMap<u64, String>,
}

enum Out {
    Ok(String),
    Fail(Error),
    NoFd(String),
}

impl Replay {
    fn ino(&mut self, ino: u64) -> String {
        let n = self.inos.len() + 1;
        self.inos
            .entry(ino)
            .or_insert_with(|| format!("I{n}"))
            .clone()
    }

    fn stat_line(&mut self, s: Stat) -> String {
        let ty = match s.file_type() {
            S_IFREG => "reg",
            S_IFDIR => "dir",
            S_IFLNK => "lnk",
            _ => "other",
        };
        let ino = self.ino(s.ino);
        format!(
            "type={ty} perm={:04o} nlink={} size={} ino={ino} blocks={} blksize={}",
            s.perm(),
            s.nlink,
            s.size,
            s.blocks,
            s.blksize
        )
    }

    fn fd(&self, label: &str) -> Result<i32, Out> {
        self.fds.get(label).copied().ok_or(Out::NoFd(label.into()))
    }

    fn run(&mut self, call: &str, a: &[&str]) -> Out {
        match self.run_inner(call, a) {
            Ok(Ok(s)) => Out::Ok(s),
            Ok(Err(e)) => Out::Fail(e),
            Err(o) => o,
        }
    }

    fn run_inner(&mut self, call: &str, a: &[&str]) -> Result<Result<String, Error>, Out> {
        let v = &mut *self.vfs;
        let p = &mut self.p;
        let cwd = AT_FDCWD;
        Ok(match call {
            "open" => {
                let r = v.open(p, cwd, &unescape(a[1]), flags(a[2]), num(a[3]) as u32);
                r.map(|fd| {
                    self.fds.insert(a[0].into(), fd);
                    format!("fd={}", fd - FIRST_FREE_FD)
                })
            }
            "close" => {
                let fd = self.fd(a[0])?;
                self.vfs.close(&mut self.p, fd).map(|_| String::new())
            }
            "closefd" => v
                .close(p, FIRST_FREE_FD + num(a[0]) as i32)
                .map(|_| String::new()),
            "read" | "pread" => {
                let fd = self.fd(a[0])?;
                let mut buf = vec![0u8; num(a[1]) as usize];
                let r = if call == "read" {
                    self.vfs.read(&mut self.p, fd, &mut buf)
                } else {
                    self.vfs.pread(&mut self.p, fd, &mut buf, num(a[2]))
                };
                r.map(|n| format!("n={n} data={}", hex(&buf[..n])))
            }
            "write" | "pwrite" => {
                let fd = self.fd(a[0])?;
                let src = unhex(a[1]);
                let r = if call == "write" {
                    self.vfs.write(&mut self.p, fd, &src)
                } else {
                    self.vfs.pwrite(&mut self.p, fd, &src, num(a[2]))
                };
                r.map(|n| format!("n={n}"))
            }
            "lseek" => {
                let fd = self.fd(a[0])?;
                let wh = match a[2] {
                    "SEEK_SET" => SEEK_SET,
                    "SEEK_CUR" => SEEK_CUR,
                    "SEEK_END" => SEEK_END,
                    n => num(n) as i32,
                };
                self.vfs
                    .lseek(&mut self.p, fd, num(a[1]), wh)
                    .map(|o| format!("off={o}"))
            }
            "dup" | "dup2" => {
                let fd = self.fd(a[0])?;
                let r = if call == "dup" {
                    self.vfs.dup(&mut self.p, fd)
                } else {
                    let to = FIRST_FREE_FD + num(a[2]) as i32;
                    self.vfs.dup2(&mut self.p, fd, to)
                };
                r.map(|n| {
                    self.fds.insert(a[1].into(), n);
                    format!("fd={}", n - FIRST_FREE_FD)
                })
            }
            "fstat" => {
                let fd = self.fd(a[0])?;
                match self.vfs.fstat(&self.p, fd) {
                    Ok(s) => Ok(self.stat_line(s)),
                    Err(e) => Err(e),
                }
            }
            "stat" | "lstat" => match v.stat(p, cwd, &unescape(a[0]), call == "stat") {
                Ok(s) => Ok(self.stat_line(s)),
                Err(e) => Err(e),
            },
            "mkdir" => v
                .mkdir(p, cwd, &unescape(a[0]), num(a[1]) as u32)
                .map(|_| String::new()),
            "rmdir" => v.rmdir(p, cwd, &unescape(a[0])).map(|_| String::new()),
            "unlink" => v.unlink(p, cwd, &unescape(a[0])).map(|_| String::new()),
            "rename" => v
                .rename(p, cwd, &unescape(a[0]), cwd, &unescape(a[1]))
                .map(|_| String::new()),
            "link" => v
                .link(p, &unescape(a[0]), &unescape(a[1]))
                .map(|_| String::new()),
            "symlink" => v
                .symlink(p, &unescape(a[0]), cwd, &unescape(a[1]))
                .map(|_| String::new()),
            "readlink" => {
                let mut buf = vec![0u8; num(a[1]) as usize];
                v.readlink(p, cwd, &unescape(a[0]), &mut buf)
                    .map(|n| format!("n={n} data={}", esc(&buf[..n])))
            }
            "ftruncate" => {
                let fd = self.fd(a[0])?;
                self.vfs
                    .ftruncate(&mut self.p, fd, num(a[1]))
                    .map(|_| String::new())
            }
            "chdir" => v.chdir(p, &unescape(a[0])).map(|_| String::new()),
            "readdir" => {
                let mut names = Vec::new();
                v.for_each_entry(p, &unescape(a[0]), |n, _| names.push(n.to_vec()))
                    .map(|_| {
                        names.sort();
                        let s: Vec<String> = names.iter().map(|n| esc(n)).collect();
                        format!("names={}", s.join(","))
                    })
            }
            "getpath" => {
                let fd = self.fd(a[0])?;
                let mut buf = [0u8; PATH_MAX];
                self.vfs
                    .getpath(&self.p, fd, &mut buf)
                    .map(|n| format!("path={}", esc(&buf[..n])))
            }
            other => panic!("unknown call {other}"),
        })
    }
}

fn line(id: &str, o: Out) -> String {
    match o {
        Out::Ok(s) => format!("{id} ok {s}").trim_end().to_string(),
        Out::Fail(Error::Errno(e)) => format!("{id} err {}", e.name()),
        Out::Fail(Error::Unsupported(w)) => format!("{id} unsupported {w}"),
        Out::Fail(Error::Console(c)) => format!("{id} unsupported console-{c}"),
        Out::NoFd(l) => format!("{id} unsupported no-fd-{l}"),
    }
}

fn build_tree(v: &mut Vfs, p: &mut Proc, w: &[&str]) {
    let path = unescape(w[2]);
    match w[1] {
        "dir" => v.mkdir(p, AT_FDCWD, &path, 0o755).unwrap(),
        "file" => {
            let fd = v
                .open(p, AT_FDCWD, &path, O_WRONLY | O_CREAT | O_EXCL, 0o644)
                .unwrap();
            v.write(p, fd, &unhex(w[3])).unwrap();
            v.close(p, fd).unwrap();
        }
        "symlink" => v.symlink(p, &unescape(w[3]), AT_FDCWD, &path).unwrap(),
        "hardlink" => v.link(p, &unescape(w[3]), &path).unwrap(),
        k => panic!("tree kind {k}"),
    }
}

/// Runs the scenario; returns (op id, was host-skip, Tirol line) in order.
fn replay(ops: &str) -> (Vec<(String, bool, String)>, Box<Vfs>, Proc) {
    let mut vfs = Box::new(Vfs::new());
    let p = vfs.new_proc();
    let mut r = Replay {
        vfs,
        p,
        fds: HashMap::new(),
        inos: HashMap::new(),
    };
    let mut out = Vec::new();
    for raw in ops.lines() {
        if raw.trim().is_empty() || raw.starts_with('#') {
            continue;
        }
        let w: Vec<&str> = raw.split(' ').collect();
        match w[0] {
            "tree" => build_tree(&mut r.vfs, &mut r.p, &w),
            "op" | "host-skip" => {
                let o = r.run(w[2], &w[3..]);
                out.push((w[1].to_string(), w[0] == "host-skip", line(w[1], o)));
            }
            k => panic!("line kind {k}"),
        }
    }
    (out, r.vfs, r.p)
}

/// `<id> ...` lines of a vector file, comments and blank lines skipped.
fn by_id(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| (l.split(' ').next().unwrap().to_string(), l.to_string()))
        .collect()
}

fn vector(name: &str) -> String {
    fs::read_to_string(format!("{}/vectors/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn scenario_matches_darwin_capture() {
    let (got, mut vfs, mut p) = replay(&vector("ops.txt"));
    let darwin = by_id(&vector("darwin.out"));
    let div = by_id(&vector("divergences.txt"));
    let escape = by_id(&vector("escape.expect"));
    let mut fails = Vec::new();
    let mut used_div = 0;
    for (id, skip, tirol) in &got {
        let host = darwin
            .get(id)
            .unwrap_or_else(|| panic!("{id} missing from darwin.out"));
        if *skip {
            assert_eq!(host, &format!("{id} skipped host"));
            match escape.get(id) {
                Some(want) if want == tirol => {}
                want => fails.push(format!("escape {id}: tirol `{tirol}` expected `{want:?}`")),
            }
        } else if let Some(want) = div.get(id) {
            used_div += 1;
            if want != tirol {
                fails.push(format!(
                    "divergence {id}: tirol `{tirol}` declared `{want}`"
                ));
            }
            if host == tirol {
                fails.push(format!(
                    "divergence {id} is declared but Tirol now matches Darwin"
                ));
            }
        } else if host != tirol {
            fails.push(format!("{id}: tirol `{tirol}` darwin `{host}`"));
        }
    }
    assert!(
        fails.is_empty(),
        "{} mismatches:\n{}",
        fails.len(),
        fails.join("\n")
    );
    assert_eq!(
        used_div,
        div.len(),
        "divergences.txt names ops that are not in ops.txt"
    );
    assert_eq!(
        got.iter().filter(|g| g.1).count(),
        escape.len(),
        "escape.expect and host-skip ops differ"
    );

    // Nothing leaks: after exit only the tree remains, with no open descriptions.
    vfs.exit_proc(&mut p);
    assert_eq!(vfs.live_open_files(), 0);
}

#[test]
fn every_darwin_line_is_replayed() {
    let (got, _, _) = replay(&vector("ops.txt"));
    let darwin = by_id(&vector("darwin.out"));
    assert_eq!(got.len(), darwin.len(), "op count differs from darwin.out");
}
