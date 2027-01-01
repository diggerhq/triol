#![cfg(feature = "unix-fs")]
use tirol_prefs::{fs::UnixFs, store::Prefs, Domain, Host, User, Value};
#[test]
fn reopen_binary_file() {
    let home = std::env::temp_dir().join(format!("tirol-prefs-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    let new = || Prefs::new(UnixFs, home.to_str().unwrap(), "HOST", false);
    let d = Domain::new("org.tirol.disk", User::Current, Host::Any).unwrap();
    let mut p = new();
    for n in 0..2 {
        p.set(&d, "key", Some(Value::Int(n))).unwrap();
        p.sync(&d).unwrap();
    }
    let path = home.join("Library/Preferences/org.tirol.disk.plist");
    assert!(std::process::Command::new("python3").args(["-I","-c","import plistlib,sys; b=open(sys.argv[1],'rb').read(); assert b==plistlib.dumps({'key':1},fmt=plistlib.FMT_BINARY)"]).arg(&path).status().unwrap().success());
    assert_eq!(new().snapshot(&d).unwrap().1, std::fs::read(path).unwrap());
    std::fs::remove_dir_all(home).unwrap();
}
