//! Host tests over an in-memory disk. The TWV1 and TSM1 writers here are small test-only
//! copies; `tools/test_sysimg.py` cross-checks the Python writer against this parser.
use super::*;
use tirol_virtio::blk::Error;

struct Mem(Vec<u8>);

impl BlockIo for Mem {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }
    fn read_only(&self) -> bool {
        true
    }
    fn read(&mut self, sector: u64, buf: &mut [u8]) -> Result<(), Error> {
        let a = sector as usize * SECTOR;
        if a + buf.len() > self.0.len() {
            return Err(Error::Range);
        }
        buf.copy_from_slice(&self.0[a..a + buf.len()]);
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }
    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

fn pad(v: &mut Vec<u8>) {
    while v.len() % SECTOR != 0 {
        v.push(0);
    }
}

/// TWV1 writer (same layout as drivers/virtio/tools/twv.py `build`).
fn twv(kind: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files = files.to_vec();
    files.sort_by(|a, b| a.0.cmp(b.0));
    let mut table = Vec::new();
    let mut data = Vec::new();
    let table_len = (files.len() * 64).div_ceil(SECTOR) * SECTOR;
    let mut off = (SECTOR + table_len) as u64;
    for (n, d) in &files {
        let mut name = [0u8; 40];
        name[..n.len()].copy_from_slice(n.as_bytes());
        table.extend_from_slice(&name);
        table.extend_from_slice(&off.to_le_bytes());
        table.extend_from_slice(&(d.len() as u64).to_le_bytes());
        table.extend_from_slice(&[0; 8]);
        let mut p = d.to_vec();
        pad(&mut p);
        off += p.len() as u64;
        data.extend_from_slice(&p);
    }
    pad(&mut table);
    let mut payload = table;
    payload.extend_from_slice(&data);
    let dig = digest(&payload);
    let mut h = vec![0u8; SECTOR];
    h[0..8].copy_from_slice(b"TIROLVOL");
    h[8..12].copy_from_slice(&1u32.to_le_bytes());
    h[12..16].copy_from_slice(&kind.to_le_bytes());
    h[16..32].copy_from_slice(&dig[..16]);
    h[32..40].copy_from_slice(&((1 + payload.len() / SECTOR) as u64).to_le_bytes());
    h[40..44].copy_from_slice(&(files.len() as u32).to_le_bytes());
    h[48..80].copy_from_slice(&dig);
    let hd = digest(&h[..480]);
    h[480..].copy_from_slice(&hd);
    h.extend_from_slice(&payload);
    h
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

enum E<'a> {
    F(&'a str, Vec<u8>, &'a str),
    L(&'a str, &'a str),
}

fn manifest(kind: &str, exec: Option<&str>, items: &[E]) -> (Vec<u8>, Vec<u8>) {
    let mut m = format!("TSM1 v=0\nkind {kind}\nversion 0.1.0\n");
    if let Some(e) = exec {
        m += &format!("exec {e}\n");
    }
    let (mut tree, mut nf, mut nl) = (Vec::new(), 0, 0);
    for it in items {
        match it {
            E::F(p, d, mode) => {
                m += &format!("file {} {} {mode} {p}\n", hex(&digest(d)), d.len());
                tree.extend_from_slice(d);
                nf += 1;
            }
            E::L(p, t) => {
                m += &format!("link {p} {t}\n");
                nl += 1;
            }
        }
    }
    m += &format!("end {nf} {nl} {}\n", tree.len());
    (m.into_bytes(), tree)
}

fn system_items() -> Vec<E<'static>> {
    let big: Vec<u8> = (0..(CHUNK * 2 + 777))
        .map(|i| (i * 7 % 251) as u8)
        .collect();
    vec![
        E::F(
            "System/Library/Frameworks/AppKit.framework/Versions/A/AppKit",
            big,
            "644",
        ),
        E::L(
            "System/Library/Frameworks/AppKit.framework/Versions/Current",
            "A",
        ),
        E::F(
            "System/Library/LaunchDaemons/com.tirol.stub.plist",
            b"<plist/>".to_vec(),
            "644",
        ),
        E::F("bin/sh", b"sh".to_vec(), "755"),
        E::F("sbin/launchd", b"launchd".to_vec(), "755"),
        E::F("usr/lib/libSystem.B.dylib", b"libSystem".to_vec(), "644"),
    ]
}

fn run(img: Vec<u8>, want: Kind, root: Option<[u8; 32]>) -> Result<Summary, Fail> {
    let mut d = Mem(img);
    let v = volume::open(&mut d, true)?;
    let mut buf = vec![0u8; MANIFEST_MAX];
    verify(&mut d, &v, want, root.as_ref(), &mut buf)
}

fn system_img(m: &[u8], t: &[u8]) -> Vec<u8> {
    twv(1, &[("kernel", b"elf"), ("manifest", m), ("tree", t)])
}

#[test]
fn good_system_verifies() {
    let (m, t) = manifest("system", None, &system_items());
    let s = run(system_img(&m, &t), Kind::System, Some(digest(&m))).unwrap();
    assert_eq!((s.files, s.links, s.bytes), (5, 1, t.len() as u64));
    assert_eq!(s.classes, [1, 1, 2, 1]);
    assert_eq!(s.root, digest(&m));
}

#[test]
fn modified_framework_is_named() {
    let (m, mut t) = manifest("system", None, &system_items());
    t[CHUNK + 5] ^= 1; // inside AppKit, in its second chunk
    let r = run(system_img(&m, &t), Kind::System, Some(digest(&m)));
    assert_eq!(r, Err(Fail::File(0)));
    assert_eq!(
        entry_path(&m, 0),
        Some(&b"System/Library/Frameworks/AppKit.framework/Versions/A/AppKit"[..])
    );
}

#[test]
fn last_file_modified_is_named() {
    let (m, mut t) = manifest("system", None, &system_items());
    let n = t.len();
    t[n - 1] ^= 0x80;
    let mut buf = m.clone();
    buf.extend_from_slice(b"stale bytes after the manifest\nfile x\n");
    assert_eq!(
        run(system_img(&m, &t), Kind::System, Some(digest(&m))),
        Err(Fail::File(5))
    );
    assert_eq!(entry_path(&buf, 5), Some(&b"usr/lib/libSystem.B.dylib"[..]));
    assert_eq!(entry_path(&buf, 6), None);
}

#[test]
fn manifest_not_matching_anchor_is_refused() {
    let (m, t) = manifest("system", None, &system_items());
    let mut other = digest(&m);
    other[0] ^= 1;
    assert_eq!(
        run(system_img(&m, &t), Kind::System, Some(other)),
        Err(Fail::Root)
    );
}

#[test]
fn consistent_tamper_of_manifest_and_tree_fails_the_anchor() {
    let good = manifest("system", None, &system_items()).0;
    let mut items = system_items();
    items[3] = E::F("bin/sh", b"evil".to_vec(), "755");
    let (m, t) = manifest("system", None, &items);
    assert_eq!(
        run(system_img(&m, &t), Kind::System, Some(digest(&good))),
        Err(Fail::Root)
    );
}

#[test]
fn missing_class_is_refused() {
    let mut items = system_items();
    items.remove(3); // bin/sh
    let (m, t) = manifest("system", None, &items);
    assert_eq!(
        run(system_img(&m, &t), Kind::System, None),
        Err(Fail::Missing("shell"))
    );
}

#[test]
fn tree_length_must_match() {
    let (m, mut t) = manifest("system", None, &system_items());
    t.push(0);
    assert_eq!(
        run(system_img(&m, &t), Kind::System, None),
        Err(Fail::TreeLength)
    );
}

#[test]
fn missing_entries_are_refused() {
    let (m, _) = manifest("system", None, &system_items());
    let img = twv(1, &[("kernel", b"elf"), ("manifest", &m)]);
    assert_eq!(run(img, Kind::System, None), Err(Fail::NoEntry("tree")));
}

#[test]
fn kind_must_match() {
    let (m, t) = manifest("system", None, &system_items());
    assert_eq!(run(system_img(&m, &t), Kind::Bundle, None), Err(Fail::Kind));
}

#[test]
fn syntax_errors_name_the_line() {
    let (good, _) = manifest("system", None, &system_items());
    let g = String::from_utf8(good).unwrap();
    let cases: Vec<(String, u32)> = vec![
        (g.replace("TSM1 v=0", "TSM1 v=1"), 1),
        (g.replace("kind system", "kind other"), 2),
        (g.replace("version 0.1.0", "version x"), 3),
        (g.replace(" 755 bin/sh", " 777 bin/sh"), 7),
        (g.replace("bin/sh", "bin/../sh"), 7),
        (g.replace("bin/sh", "/bin/sh"), 7),
        (
            g.replace(
                "link System/Library/Frameworks/AppKit.framework/Versions/Current A",
                "link System/Library/Frameworks/AppKit.framework/Versions/Current /A",
            ),
            5,
        ),
        (g.replace("end 5 1", "end 5 2"), 10),
        (g.replace("end 5 1", "end 05 1"), 10),
        (g.clone() + "file x\n", 10),
    ];
    for (c, line) in cases {
        let r = Manifest::parse(c.as_bytes());
        assert_eq!(r.err(), Some(Fail::Syntax(line)), "{c}");
    }
    let upper = g.replacen(
        &g[g.find("file ").unwrap() + 5..g.find("file ").unwrap() + 6],
        "A",
        1,
    );
    assert!(Manifest::parse(upper.as_bytes()).is_err());
    assert_eq!(
        Manifest::parse(&g.as_bytes()[..g.len() - 1]).err(),
        Some(Fail::Syntax(0))
    );
}

#[test]
fn unsorted_paths_are_refused() {
    let mut items = system_items();
    items.swap(3, 4);
    let (m, _) = manifest("system", None, &items);
    assert!(matches!(Manifest::parse(&m), Err(Fail::Syntax(_))));
}

#[test]
fn oversized_manifest_is_refused() {
    let (m, t) = manifest("system", None, &system_items());
    let mut big = m.clone();
    big.resize(MANIFEST_MAX + 1, b'\n');
    assert_eq!(
        run(system_img(&big, &t), Kind::System, None),
        Err(Fail::ManifestSize)
    );
}

fn macho(cpu: u32, sub: u32, ft: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for w in [0xfeed_facfu32, cpu, sub, ft, 0, 0, 0, 0] {
        v.extend_from_slice(&w.to_le_bytes());
    }
    v
}

#[test]
fn bundle_exec_head_is_captured() {
    let exe = macho(0x0100_000c, 0, 2);
    let items = [
        E::F("Contents/Info.plist", b"<plist/>".to_vec(), "644"),
        E::F("Contents/MacOS/Hello", exe.clone(), "755"),
    ];
    let (m, t) = manifest("bundle", Some("Contents/MacOS/Hello"), &items);
    let s = run(
        twv(2, &[("manifest", &m), ("tree", &t)]),
        Kind::Bundle,
        None,
    )
    .unwrap();
    assert_eq!(s.exec.unwrap().as_bytes(), b"Contents/MacOS/Hello");
    assert_eq!(&s.exec_head[..], &exe[..]);
    assert_eq!(check_exec(&s.exec_head, s.exec_len), Ok(()));
}

#[test]
fn bundle_without_exec_is_refused() {
    let items = [E::F("Contents/Info.plist", b"<plist/>".to_vec(), "644")];
    let (m, _) = manifest("bundle", Some("Contents/MacOS/Hello"), &items);
    assert_eq!(Manifest::parse(&m).err(), Some(Fail::NoExec));
}

#[test]
fn exec_checks() {
    let h = |v: Vec<u8>| -> [u8; 32] { v.try_into().unwrap() };
    assert_eq!(
        check_exec(&h(macho(0x0100_0007, 3, 2)), 32),
        Err(ExecFail::CpuType)
    );
    assert_eq!(
        check_exec(&h(macho(0x0100_000c, 2, 2)), 32),
        Err(ExecFail::CpuType)
    );
    assert_eq!(
        check_exec(&h(macho(0x0100_000c, 0, 6)), 32),
        Err(ExecFail::FileType)
    );
    let mut bad = macho(0x0100_000c, 0, 2);
    bad[0] = 0xce;
    assert_eq!(check_exec(&h(bad), 32), Err(ExecFail::Magic));
    assert_eq!(
        check_exec(&h(macho(0x0100_000c, 0, 2)), 31),
        Err(ExecFail::Short)
    );
}
