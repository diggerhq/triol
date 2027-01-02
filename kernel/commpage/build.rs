// Cargo exposes the root profile here even if release enables debug assertions.
fn main() {
    if cfg!(feature = "test-seed") && std::env::var("PROFILE").as_deref() != Ok("debug") {
        panic!("test-seed requires a debug profile");
    }
}
