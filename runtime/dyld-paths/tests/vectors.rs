//! Runs every case in vectors/v0.json against the resolver.

mod common;
use common::json::{parse, J};
use tirol_dyld_paths::*;

fn ver(v: Option<&J>) -> Version {
    v.map(|j| Version::parse(j.str()).expect("version"))
        .unwrap_or(Version::new(1, 0, 0))
}

fn kind(s: &str) -> FileKind {
    match s {
        "dylib" => FileKind::Dylib,
        "bundle" => FileKind::Bundle,
        "executable" => FileKind::Executable,
        "other_macho" => FileKind::OtherMachO,
        "wrong_arch" => FileKind::WrongArch,
        "not_macho" => FileKind::NotMachO,
        "malformed" => FileKind::Malformed,
        _ => panic!("kind {s}"),
    }
}

fn dep_kind(s: &str) -> DepKind {
    match s {
        "normal" => DepKind::Normal,
        "weak" => DepKind::Weak,
        "reexport" => DepKind::Reexport,
        "upward" => DepKind::Upward,
        _ => panic!("dep kind {s}"),
    }
}

pub fn store_of(j: &J) -> MemStore {
    let mut st = MemStore::new();
    for (path, n) in j.obj() {
        if let Some(t) = n.get("link") {
            st.insert(path, Node::Link(t.str().to_string()));
            continue;
        }
        let k = kind(n.get("kind").map(|k| k.str()).unwrap_or("dylib"));
        let mut info = ImageInfo::of_kind(k);
        if k == FileKind::Dylib {
            info.install_name = Some(n.get("id").map(|i| i.str()).unwrap_or(path).to_string());
        }
        info.current = ver(n.get("current"));
        info.compat = ver(n.get("compat"));
        if let Some(r) = n.get("rpaths") {
            info.rpaths = r.arr().iter().map(|x| x.str().to_string()).collect();
        }
        if let Some(d) = n.get("deps") {
            for d in d.arr() {
                let (p, dk, c) = match d {
                    J::Str(s) => (s.clone(), DepKind::Normal, Version::new(1, 0, 0)),
                    _ => (
                        d.get("path").unwrap().str().to_string(),
                        dep_kind(d.get("kind").map(|k| k.str()).unwrap_or("normal")),
                        ver(d.get("compat")),
                    ),
                };
                info.deps.push(Dep {
                    path: p,
                    kind: dk,
                    compat: c,
                    current: c,
                });
            }
        }
        st.insert(path, Node::File(info));
    }
    st
}

pub fn profile_of(j: Option<&J>) -> Profile {
    let Some(j) = j else {
        return Profile::macos_cli();
    };
    if let J::Str(s) = j {
        return match s.as_str() {
            "macos_cli" => Profile::macos_cli(),
            "restricted" => Profile::restricted(),
            _ => panic!("profile {s}"),
        };
    }
    let mut p = profile_of(j.get("base"));
    if let Some(c) = j.get("cwd") {
        p.cwd = Some(c.str().to_string());
    }
    if let Some(m) = j.get("max_images") {
        p.max_images = m.num() as usize;
    }
    p
}

fn img(l: &Loaded) -> J {
    J::Arr(vec![
        J::Str(l.path.clone()),
        J::Str(l.real.clone()),
        J::Str(l.origin.name().to_string()),
    ])
}

fn err(e: &Error) -> J {
    let mut m = std::collections::BTreeMap::new();
    m.insert("class".into(), J::Str(e.class().into()));
    m.insert("text".into(), J::Str(e.to_string()));
    match e {
        Error::LibraryNotLoaded {
            path,
            referenced_from,
            no_rpaths,
            tried,
            ..
        } => {
            m.insert("path".into(), J::Str(path.clone()));
            m.insert("referenced_from".into(), J::Str(referenced_from.clone()));
            m.insert("no_rpaths".into(), J::Bool(*no_rpaths));
            m.insert(
                "tried".into(),
                J::Arr(
                    tried
                        .iter()
                        .map(|t| {
                            J::Arr(vec![J::Str(t.path.clone()), J::Str(t.reason.name().into())])
                        })
                        .collect(),
                ),
            );
        }
        Error::IncompatibleVersion {
            client,
            required,
            library,
            provided,
        } => {
            m.insert("client".into(), J::Str(client.clone()));
            m.insert("required".into(), J::Str(required.to_string()));
            m.insert("library".into(), J::Str(library.clone()));
            m.insert("provided".into(), J::Str(provided.to_string()));
        }
        _ => {}
    }
    J::Obj(m)
}

/// Every key in `want` must match `got`; keys only in `got` are ignored.
fn check_subset(case: &str, what: &str, want: &J, got: &J, fails: &mut Vec<String>) {
    match (want, got) {
        (J::Obj(w), J::Obj(g)) => {
            for (k, wv) in w {
                match g.get(k) {
                    Some(gv) => check_subset(case, &format!("{what}.{k}"), wv, gv, fails),
                    None => fails.push(format!("{case}: {what}.{k} missing, want {wv:?}")),
                }
            }
        }
        (J::Arr(w), J::Arr(g)) if w.len() == g.len() => {
            for (i, (wv, gv)) in w.iter().zip(g).enumerate() {
                check_subset(case, &format!("{what}[{i}]"), wv, gv, fails);
            }
        }
        _ if want != got => {
            fails.push(format!("{case}: {what}\n   want {want:?}\n    got {got:?}"))
        }
        _ => {}
    }
}

pub fn env_of(j: Option<&J>) -> Vec<(String, String)> {
    j.map(|e| {
        e.obj()
            .iter()
            .map(|(k, v)| (k.clone(), v.str().to_string()))
            .collect()
    })
    .unwrap_or_default()
}

fn merged_store(c: &J, stores: Option<&J>) -> J {
    let mut m = std::collections::BTreeMap::new();
    if let Some(b) = c.get("base_store") {
        let base = stores.and_then(|s| s.get(b.str())).expect("base_store");
        m.extend(base.obj().clone());
    }
    if let Some(own) = c.get("store") {
        m.extend(own.obj().clone());
    }
    J::Obj(m)
}

fn run_case(c: &J, stores: Option<&J>, fails: &mut Vec<String>) {
    let name = c.get("name").unwrap().str();
    let store = store_of(&merged_store(c, stores));
    let env = env_of(c.get("env"));
    let expect = c.get("expect").unwrap();
    let main = c.get("main").unwrap().str();
    let got_launch = match launch(&store, profile_of(c.get("profile")), &env, main) {
        Err(e) => {
            let mut m = std::collections::BTreeMap::new();
            m.insert("error".into(), err(&e));
            J::Obj(m)
        }
        Ok(mut s) => {
            let mut m = std::collections::BTreeMap::new();
            m.insert("images".into(), J::Arr(s.images.iter().map(img).collect()));
            m.insert(
                "ignored_env".into(),
                J::Arr(
                    s.settings
                        .ignored
                        .iter()
                        .map(|k| J::Str(k.clone()))
                        .collect(),
                ),
            );
            m.insert(
                "links".into(),
                J::Arr(
                    s.links
                        .iter()
                        .map(|l| {
                            J::Arr(vec![
                                J::Num(l.from as i64),
                                J::Num(l.dep as i64),
                                l.to.map(|t| J::Num(t as i64)).unwrap_or(J::Null),
                            ])
                        })
                        .collect(),
                ),
            );
            let mut ops = Vec::new();
            for op in c.get("ops").map(|o| o.arr()).unwrap_or(&[]) {
                assert_eq!(op.get("op").unwrap().str(), "dlopen");
                let caller_real = op.get("caller").unwrap().str();
                let caller = s
                    .images
                    .iter()
                    .position(|i| i.real == caller_real)
                    .unwrap_or_else(|| panic!("{name}: caller {caller_real} not loaded"));
                let before = s.images.len();
                let mut r = std::collections::BTreeMap::new();
                match s.dlopen(caller, op.get("path").unwrap().str()) {
                    Ok(i) => {
                        r.insert("result".into(), img(&s.images[i]));
                        r.insert(
                            "added".into(),
                            J::Arr(s.images[before..].iter().map(img).collect()),
                        );
                    }
                    Err(e) => {
                        r.insert("error".into(), err(&e));
                    }
                }
                r.insert("images_after".into(), J::Num(s.images.len() as i64));
                ops.push(J::Obj(r));
            }
            m.insert("ops".into(), J::Arr(ops));
            J::Obj(m)
        }
    };
    let before = fails.len();
    check_subset(name, "expect", expect, &got_launch, fails);
    if fails.len() > before && std::env::var("DPATHS_SHOW").is_ok() {
        eprintln!("{name} got: {got_launch:?}");
    }
}

#[test]
fn vectors_v0() {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/v0.json")).unwrap();
    let v = parse(&text);
    assert_eq!(v.get("v").unwrap().num(), 0);
    let cases = v.get("cases").unwrap().arr();
    assert!(cases.len() >= 10);
    let mut fails = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for c in cases {
        assert!(
            names.insert(c.get("name").unwrap().str().to_string()),
            "duplicate case name"
        );
        let src = c.get("source").unwrap().str();
        assert!(matches!(src, "documented" | "mac_recorded"), "source {src}");
        run_case(c, v.get("stores"), &mut fails);
    }
    if !fails.is_empty() {
        panic!("{} mismatch(es):\n{}", fails.len(), fails.join("\n"));
    }
    println!("PASS {} vector cases", cases.len());
}
