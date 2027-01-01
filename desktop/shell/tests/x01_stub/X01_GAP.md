# X01 interface gap (X03 request)

Checked against worker/X01 at 03569a4. `tirol_compositor::{scene::Compositor, server::Server}`
has no surface the shell can drive. This does not compile against X01 today:

```rust
use tirol_compositor::server::Server;
fn shell_needs<M>(s: &mut Server<M>) {
    for t in s.toplevels() {}            // no list of (client, toplevel, app_id, rect, stacking)
    s.activate(toplevel);                // no raise / keyboard focus
    s.request_close(toplevel);           // no xdg_toplevel.close to the client
    while let Some(e) = s.poll_event() {} // no ClientExited / ToplevelMapped / Unmapped events
    s.spawn("NOTES");                    // no way to start a client (needs a process runtime)
}
```

`xdg_toplevel.set_app_id` is parsed but only logged (server.rs, the TOPLEVEL log line).
X03 stands in with `tests/x01_stub` behind `tirol_shell::host::WindowHost`; see `src/host.rs`
for the one-to-one mapping. Proposed child: **X01b compositor WM hooks** (owner path
desktop/compositor/, needs X01), exposing the five calls above; then an X03 adapter crate
implements `WindowHost` over it and replaces the stub.
