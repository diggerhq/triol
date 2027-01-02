#[path = "../hosts.rs"]
mod hosts;
use tirol_vfs::{consts::*, Vfs};

#[test]
fn creates_once_and_preserves_local_configuration() {
    let mut fs = Vfs::new();
    let p = &mut fs.new_proc();
    hosts::seed(&mut fs, p).unwrap();
    let fd = fs.open(p, AT_FDCWD, b"/etc/hosts", O_RDWR, 0).unwrap();
    assert_eq!(fd, 3);
    let mut buf = [0; 128];
    let n = fs.read(p, fd, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"127.0.0.1 localhost\n::1 localhost\n");
    let extra = b"127.0.0.2 local-test\n";
    assert_eq!(fs.write(p, fd, extra).unwrap(), extra.len());
    fs.close(p, fd).unwrap();
    hosts::seed(&mut fs, p).unwrap();
    let fd = fs.open(p, AT_FDCWD, b"/etc/hosts", O_RDONLY, 0).unwrap();
    let end = fs.read(p, fd, &mut buf).unwrap();
    assert_eq!(&buf[n..end], extra);
    fs.close(p, fd).unwrap();
}
