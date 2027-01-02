use tirol_codesign::CsProcess;
fn main() {
    let mut bytes = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    CsProcess::load_enforced(1,1, &bytes).unwrap();
    bytes[4096] ^= 1;
    assert!(CsProcess::load_enforced(1,1,&bytes).is_err());
    println!("K08 accepted signed executable and rejected modified page");
}
