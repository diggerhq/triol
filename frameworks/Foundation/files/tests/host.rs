use files::*;
use std::{fs, io, path::PathBuf};
struct Info(String);
impl InfoDictionary for Info {
    fn string(&self, k: &str) -> Option<&str> {
        self.0
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|(key, _)| *key == k)
            .map(|(_, s)| s)
    }
}
#[derive(Default)]
struct Store(std::collections::BTreeMap<(String, String), String>);
impl Preferences for Store {
    type Value = String;
    type Error = ();
    fn copy(&mut self, app: &str, key: &str) -> Result<Option<String>, ()> {
        if key == "broken" {
            return Err(());
        }
        Ok(self.0.get(&(app.into(), key.into())).cloned())
    }
    fn set(&mut self, app: &str, key: &str, value: Option<&String>) -> Result<(), ()> {
        let k = (app.into(), key.into());
        if let Some(v) = value {
            self.0.insert(k, v.clone());
        } else {
            self.0.remove(&k);
        }
        Ok(())
    }
    fn synchronize(&mut self, _: &str) -> Result<(), ()> {
        Ok(())
    }
}
struct Host;
impl Trap for Host {
    fn unsupported(&self, reason: &'static str) -> ! {
        panic!("T0 UNSUPPORTED 1 {}", reason)
    }
}
fn root() -> PathBuf {
    std::env::var_os("FIXTURE").unwrap().into()
}
#[test]
#[should_panic(expected = "T0 UNSUPPORTED 1 nsurl_bookmark")]
fn unsupported_bookmark() {
    FileUrl::new(&root()).unwrap().bookmark_data(&Host)
}
#[test]
fn files() -> io::Result<()> {
    let p = ProcessInfo::current();
    assert!(
        p.pid > 0
            && !p.arguments.is_empty()
            && p.environment.contains_key(std::ffi::OsStr::new("FIXTURE"))
    );
    let dir = FileUrl::new(&root().join("a/b"))?;
    FileManager::create_directory(&dir)?;
    let u = FileUrl::new(&dir.path().join("é #%"))?;
    assert!(u.absolute_string().ends_with("/%C3%A9%20%23%25"));
    assert!(!FileManager::exists(&u)?);
    assert!(FileUrl::resolve_reference(&u.path_reference()).is_err());
    fs::write(u.path(), b"abc")?;
    assert_eq!(FileUrl::resolve_reference(&u.path_reference())?, u);
    assert!(FileUrl::resolve_reference(b"N04\0../x").is_err());
    let mut h = FileHandle::open(&u, true)?;
    h.seek(1)?;
    h.write(b"z")?;
    h.seek(0)?;
    let mut buf = [0; 3];
    assert_eq!(h.read(&mut buf)?, 3);
    assert_eq!(&buf, b"azc");
    assert_eq!(h.read(&mut buf)?, 0);
    h.synchronize()?;
    h.close();
    assert!(FileHandle::open(&u, false)?.write(b"x").is_err());
    fs::write(u.path(), vec![0; 1048577])?;
    assert_eq!(
        FileManager::contents(&u).unwrap_err().kind(),
        io::ErrorKind::FileTooLarge
    );
    Ok(())
}
#[test]
fn bundles() -> io::Result<()> {
    let bundle = Bundle::open(&FileUrl::new(&root())?, |b| {
        Ok(Info(String::from_utf8(b.to_vec()).unwrap()))
    })?;
    assert_eq!(bundle.identifier(), Some("org.tirol.N04"));
    for case in fs::read_to_string(root().join("cases"))?.lines() {
        let (langs, expected) = case.split_once(':').unwrap();
        let langs: Vec<_> = langs.split(',').collect();
        assert_eq!(
            FileManager::contents(&bundle.resource("hello.txt", &langs)?.unwrap())?,
            expected.as_bytes(),
            "language order {langs:?}"
        );
    }
    assert!(bundle.resource("../Info.plist", &[]).is_err());
    assert!(bundle.resource("hello.txt", &["../fr"]).is_err());
    assert!(bundle.resource("missing", &[])?.is_none());
    fs::write(root().join("Contents/Resources/hello.txt"), "global")?;
    assert_eq!(
        FileManager::contents(&bundle.resource("hello.txt", &["fr"])?.unwrap())?,
        b"global"
    );
    Ok(())
}
#[test]
fn defaults() {
    let mut d = Defaults::new("org.tirol.N04", Store::default());
    d.registration.insert("key".into(), "fallback".into());
    d.registration.insert("broken".into(), "fallback".into());
    assert!(d.get("broken").is_err());
    d.set("key", Some(&"app".into())).unwrap();
    d.arguments.insert("key".into(), "argument".into());
    assert_eq!(d.get("key").unwrap().unwrap(), "argument");
    d.arguments.clear();
    assert_eq!(d.get("key").unwrap().unwrap(), "app");
    d.set("key", None).unwrap();
    assert_eq!(d.get("key").unwrap().unwrap(), "fallback");
}
