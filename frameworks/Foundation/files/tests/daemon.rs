mod common;
#[allow(dead_code)]
mod files;
use files::{
    y02::{Info, Persistent},
    Bundle, Defaults, FileManager, FileUrl,
};
use tirol_prefs::{domain::ANY_APPLICATION, Value};
#[test]
fn bundle_to_daemon() {
    let root = std::path::PathBuf::from(std::env::var_os("FIXTURE").unwrap());
    assert!(Info::decode(b"bplist00").is_err());
    let b = Bundle::open(&FileUrl::new(&root).unwrap(), Info::decode).unwrap();
    let app = b.identifier().unwrap();
    assert_eq!(app, "org.tirol.N04");
    let mut w = common::World::new(2);
    let global = Value::String("global".into());
    w.client(0, |c, p| {
        c.set_app_value(p, "message", Some(&global), ANY_APPLICATION)
    })
    .unwrap();
    for case in std::fs::read_to_string(root.join("cases")).unwrap().lines() {
        let (langs, expected) = case.split_once(':').unwrap();
        let u = b
            .resource("hello.txt", &langs.split(',').collect::<Vec<_>>())
            .unwrap()
            .unwrap();
        let text = String::from_utf8(FileManager::contents(&u).unwrap()).unwrap();
        assert_eq!(text, expected);
        w.client(0, |c, p| {
            let mut d = Defaults::new(app, Persistent(c, p));
            d.set("message", Some(&Value::String(text))).unwrap();
            d.synchronize().unwrap();
        });
        w.client(1, |c, p| {
            let mut d = Defaults::new(app, Persistent(c, p));
            d.synchronize().unwrap();
            assert_eq!(
                d.get("message").unwrap(),
                Some(Value::String(expected.into()))
            );
        });
    }
    w.fs.0.borrow_mut().fail_replace = 1;
    w.client(0, |c, p| {
        let mut d = Defaults::new(app, Persistent(c, p));
        d.set("message", None).unwrap();
        d.set("other", Some(&Value::Int(1))).unwrap();
        assert!(d.synchronize().is_err());
        d.synchronize().unwrap();
        assert_eq!(d.get("message").unwrap(), Some(global));
    });
    w.teardown();
}
