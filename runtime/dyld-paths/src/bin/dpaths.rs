//! dpaths: runs the resolver over a directory tree that stands in for the guest image store.
//! Test configuration only (host file system); the library itself never touches one.
//!
//! dpaths --root DIR --main /abs/path [--profile macos_cli|restricted] [--cwd /abs]
//!        [--env NAME=VALUE]... [--dlopen /caller/real/path=PATH]... [--info /abs/path]...
//!
//! Prints one JSON object per line: `launch`, then one per `--dlopen`, or with `--info` the
//! reader's view of single files (for the llvm-objdump cross-check).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tirol_dyld_paths::macho::read_image;
use tirol_dyld_paths::*;

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn walk(root: &Path, dir: &Path, store: &mut MemStore, files: &mut BTreeMap<String, ImageInfo>) {
    let mut ents: Vec<_> = fs::read_dir(dir)
        .expect("read_dir")
        .map(|e| e.unwrap())
        .collect();
    ents.sort_by_key(|e| e.file_name());
    for e in ents {
        let p = e.path();
        let rel = format!(
            "/{}",
            p.strip_prefix(root).unwrap().to_str().expect("utf-8 path")
        );
        let ft = e.file_type().unwrap();
        if ft.is_symlink() {
            let t = fs::read_link(&p).unwrap();
            store.insert(&rel, Node::Link(t.to_str().unwrap().to_string()));
        } else if ft.is_dir() {
            walk(root, &p, store, files);
        } else {
            let info = read_image(&fs::read(&p).unwrap());
            files.insert(rel.clone(), info.clone());
            store.insert(&rel, Node::File(info));
        }
    }
}

fn img(l: &Loaded) -> String {
    format!("[{},{},{}]", q(&l.path), q(&l.real), q(l.origin.name()))
}

fn err(e: &Error) -> String {
    let mut s = format!(
        "{{\"class\":{},\"text\":{}",
        q(e.class()),
        q(&e.to_string())
    );
    match e {
        Error::LibraryNotLoaded {
            path,
            referenced_from,
            tried,
            no_rpaths,
            ..
        } => {
            let t: Vec<String> = tried
                .iter()
                .map(|t| format!("[{},{}]", q(&t.path), q(t.reason.name())))
                .collect();
            s += &format!(
                ",\"path\":{},\"referenced_from\":{},\"no_rpaths\":{},\"tried\":[{}]",
                q(path),
                q(referenced_from),
                no_rpaths,
                t.join(",")
            );
        }
        Error::IncompatibleVersion {
            client,
            required,
            library,
            provided,
        } => {
            s += &format!(
                ",\"client\":{},\"required\":\"{required}\",\"library\":{},\"provided\":\"{provided}\"",
                q(client),
                q(library)
            );
        }
        _ => {}
    }
    s + "}"
}

fn info_json(path: &str, i: &ImageInfo) -> String {
    let deps: Vec<String> = i
        .deps
        .iter()
        .map(|d| {
            format!(
                "[{},{},\"{}\",\"{}\"]",
                q(&d.path),
                q(d.kind.name()),
                d.compat,
                d.current
            )
        })
        .collect();
    let rp: Vec<String> = i.rpaths.iter().map(|r| q(r)).collect();
    format!(
        "{{\"info\":{},\"kind\":{},\"id\":{},\"compat\":\"{}\",\"current\":\"{}\",\"rpaths\":[{}],\"deps\":[{}]}}",
        q(path),
        q(i.kind.name()),
        i.install_name.as_deref().map(q).unwrap_or("null".into()),
        i.compat,
        i.current,
        rp.join(","),
        deps.join(",")
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut root, mut main, mut profile, mut cwd) = (None, None, Profile::macos_cli(), None);
    let (mut env, mut opens, mut infos) = (Vec::new(), Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let v = it.next().unwrap_or_else(|| panic!("{a} needs a value"));
        match a.as_str() {
            "--root" => root = Some(v.clone()),
            "--main" => main = Some(v.clone()),
            "--profile" => {
                profile = match v.as_str() {
                    "macos_cli" => Profile::macos_cli(),
                    "restricted" => Profile::restricted(),
                    _ => panic!("profile {v}"),
                }
            }
            "--cwd" => cwd = Some(v.clone()),
            "--env" => {
                let (k, x) = v.split_once('=').expect("NAME=VALUE");
                env.push((k.to_string(), x.to_string()));
            }
            "--dlopen" => opens.push(v.split_once('=').expect("CALLER=PATH")),
            "--info" => infos.push(v.clone()),
            _ => panic!("unknown argument {a}"),
        }
    }
    profile.cwd = cwd.or(profile.cwd);
    let root = root.expect("--root");
    let mut store = MemStore::new();
    let mut files = BTreeMap::new();
    walk(Path::new(&root), Path::new(&root), &mut store, &mut files);
    if !infos.is_empty() {
        for p in infos {
            println!(
                "{}",
                info_json(&p, files.get(&p).expect("--info path not a file"))
            );
        }
        return;
    }
    let main = main.expect("--main");
    match launch(&store, profile, &env, &main) {
        Err(e) => println!("{{\"launch\":{{\"error\":{}}}}}", err(&e)),
        Ok(mut s) => {
            let ims: Vec<String> = s.images.iter().map(img).collect();
            println!("{{\"launch\":{{\"images\":[{}]}}}}", ims.join(","));
            for (caller, path) in opens {
                let c = s
                    .images
                    .iter()
                    .position(|i| i.real == caller)
                    .expect("caller not loaded");
                match s.dlopen(c, path) {
                    Ok(i) => println!(
                        "{{\"dlopen\":{},\"result\":{}}}",
                        q(path),
                        img(&s.images[i])
                    ),
                    Err(e) => println!("{{\"dlopen\":{},\"error\":{}}}", q(path), err(&e)),
                }
            }
        }
    }
}
