//! tirol-compositor-host: runs the X01 compositor on a Linux host so real
//! libwayland clients can connect. The framebuffer is a plain buffer in the
//! V01 layout (XRGB8888, stride = width * 4); `readback PATH` on stdin writes
//! it as PPM, the same format as the QEMU screendump used for guest runs.
//!
//! Usage: tirol-compositor-host --socket PATH [--width 800] [--height 600]
//!        [--scale 2] [--background 0x1d2b36]
//! stdin commands: `readback PATH`, `quit` (EOF also quits).

use std::io::{BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Instant;

use tirol_compositor::fb::FrameBuffer;
use tirol_compositor::host::{self, HostMemory, PollFd, POLLERR, POLLHUP, POLLIN};
use tirol_compositor::scene::Compositor;
use tirol_compositor::server::{ClientId, Server};

fn arg(args: &[String], name: &str, default: &str) -> String {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| default.to_string())
}

fn num(s: &str) -> i64 {
    match s.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16),
        None => s.parse(),
    }
    .unwrap_or_else(|_| panic!("bad number {s}"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let socket = arg(&args, "--socket", "");
    if socket.is_empty() {
        eprintln!("usage: tirol-compositor-host --socket PATH [--width W] [--height H] [--scale S] [--background 0xRRGGBB]");
        std::process::exit(2);
    }
    let w = num(&arg(&args, "--width", "800")) as i32;
    let h = num(&arg(&args, "--height", "600")) as i32;
    let scale = num(&arg(&args, "--scale", "2")) as i32;
    let bg = num(&arg(&args, "--background", "0x1d2b36")) as u32;
    let stride = w * 4;
    let mut fbmem = vec![0u8; (stride * h) as usize];

    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).expect("bind socket");
    listener.set_nonblocking(true).expect("nonblocking");
    let mut server = Server::new(Compositor::new(w, h, scale, bg), HostMemory);
    let mut clients: Vec<(ClientId, UnixStream, Vec<u8>)> = Vec::new();
    let start = Instant::now();
    let stdout = std::io::stdout();
    let say = |s: &str| {
        let mut o = stdout.lock();
        let _ = writeln!(o, "{s}");
        let _ = o.flush();
    };
    say(&format!(
        "TIROL COMPOSITOR READY {w}x{h} scale {scale} socket {socket}"
    ));
    let mut stdin = std::io::BufReader::new(std::io::stdin());

    loop {
        let mut pfds = vec![
            PollFd {
                fd: 0,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: listener.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            },
        ];
        pfds.extend(clients.iter().map(|(_, s, _)| PollFd {
            fd: s.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        }));
        host::poll_fds(&mut pfds, 1000).expect("poll");

        if pfds[0].revents & (POLLIN | POLLHUP | POLLERR) != 0 {
            let mut line = String::new();
            if stdin.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some("readback"), Some(path)) => {
                    // Composite anything pending first, as a scanout would before a screendump.
                    let t = start.elapsed().as_millis() as u32;
                    server.render(&mut FrameBuffer::new(&mut fbmem, w, h, stride), t);
                    std::fs::write(path, host::ppm(&fbmem, w, h, stride)).expect("write readback");
                    say(&format!("READBACK OK {path}"));
                }
                (Some("quit"), _) => break,
                (Some(cmd), _) => say(&format!("UNKNOWN COMMAND {cmd}")),
                (None, _) => {}
            }
        }
        if pfds[1].revents & POLLIN != 0 {
            while let Ok((s, _)) = listener.accept() {
                let id = server.add_client();
                clients.push((id, s, Vec::new()));
            }
        }
        let mut gone = Vec::new();
        for (i, p) in pfds[2..].iter().enumerate() {
            if p.revents == 0 {
                continue;
            }
            let (id, s, inbuf) = &mut clients[i];
            let mut buf = [0u8; 4096];
            let mut fds = Vec::new();
            match host::recv_with_fds(s.as_raw_fd(), &mut buf, &mut fds) {
                Ok(0) | Err(_) => {
                    for fd in fds {
                        host::close_fd(fd);
                    }
                    gone.push(*id);
                    continue;
                }
                Ok(n) => {
                    for fd in fds {
                        server.push_fd(*id, fd);
                    }
                    inbuf.extend_from_slice(&buf[..n]);
                    server.dispatch(*id, inbuf);
                }
            }
        }
        if server.wants_render() {
            let t = start.elapsed().as_millis() as u32;
            let painted = server.render(&mut FrameBuffer::new(&mut fbmem, w, h, stride), t);
            if !painted.is_empty() {
                let b = painted.bounds();
                say(&format!(
                    "RENDER rects {} area {} bounds {},{} {}x{}",
                    painted.rects().len(),
                    painted.area(),
                    b.x,
                    b.y,
                    b.w,
                    b.h
                ));
            }
        }
        for (id, s, _) in clients.iter_mut() {
            let out = server.take_output(*id);
            if !out.is_empty() && s.write_all(&out).is_err() {
                gone.push(*id);
            }
            if server.is_dead(*id) {
                gone.push(*id);
            }
        }
        for line in server.take_log() {
            say(&line);
        }
        gone.sort();
        gone.dedup();
        for id in gone {
            server.remove_client(id);
            clients.retain(|(c, _, _)| *c != id);
        }
        for line in server.take_log() {
            say(&line);
        }
    }
    let _ = std::fs::remove_file(&socket);
    let _ = std::io::stdin().read(&mut [0u8; 0]);
}
