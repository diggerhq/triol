// SPDX-License-Identifier: Apache-2.0
// Host-only K08 comparison. Never execute the fixture or query an OS process.
use tirol_codesign::{csops, CsProcess};

fn main() {
    let image = std::fs::read(std::env::args_os().nth(1).unwrap()).unwrap();
    let mut task = CsProcess::load_enforced(42, 1, &image).unwrap();
    let sig = task.signature().unwrap();
    assert_eq!(sig.cd.flags, 2);
    assert!(sig.entitlements.is_none() && sig.der_entitlements.is_none());
    for (op, size) in [(0, 4), (7, 8), (7, 4096), (16, 8), (16, 4096)] {
        let mut buf = vec![0xa5; size];
        let result = csops(std::slice::from_mut(&mut task), 42, 42, op, &mut buf).unwrap();
        assert!(result.kill.is_none());
        assert_eq!(result.written, if op == 0 { 4 } else { 0 });
        let changed = buf.iter().filter(|&&v| v != 0xa5).count();
        let zero = buf.iter().filter(|&&v| v == 0).count();
        let mask = buf
            .iter()
            .take(8)
            .enumerate()
            .fold(0u8, |m, (i, &v)| m | (u8::from(v != 0xa5) << i));
        let flags = if op == 0 {
            format!("{:08x}", u32::from_ne_bytes(buf.try_into().unwrap()))
        } else {
            "-".to_owned()
        };
        println!("{op} {size} {changed} {zero} {mask} {flags}");
    }
}
