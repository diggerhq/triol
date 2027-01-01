// Test-only, single-core virt ELF. QEMU's ELF loader initializes .bss.
// Stack grows down in reserved RAM above the image, no interrupts or other users.
#![no_std]
#![no_main]
use tirol_events::fdlayer::FdLayer;
use tirol_tty::{consts::*, Dev, Error, Handle, OpenFlags, Signals, Ttys};
use tirol_vfs::{consts::*, Vfs};

core::arch::global_asm!(
    r#"
.section .text.entry,"ax"
.global _start
_start:
    ldr x0, =stack_top
    mov sp, x0
    bl run
"#
);

// Sole owner of virt's PL011, identity addressed with MMU off. Access only
// aligned data and flag registers, volatile so each FIFO operation occurs once.
const UART: *mut u32 = 0x09000000 as *mut u32;
fn send(bytes: &[u8]) {
    unsafe {
        for &b in bytes {
            while UART.add(6).read_volatile() & 32 != 0 {}
            UART.write_volatile(b.into());
        }
    }
}
fn receive() -> u8 {
    unsafe {
        while UART.add(6).read_volatile() & 16 != 0 {}
        UART.read_volatile() as u8
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    send(b"T0 PANIC i05_probe\n");
    loop {
        core::hint::spin_loop()
    }
}

const SHELL: i32 = 10;
const CAT: i32 = 20;
#[derive(Default)]
struct Delivery(Option<(i32, u8)>);
impl Signals for Delivery {
    fn signal_pgrp(&mut self, group: i32, sig: u8) {
        assert!(self.0.replace((group, sig)).is_none());
    }
    fn signal_pid(&mut self, _: i32, _: u8) {
        panic!()
    }
}
struct Console {
    tty: Ttys,
    handle: Handle,
    signals: Delivery,
}
impl Console {
    fn flush(&mut self) {
        let mut buf = [0; 128];
        loop {
            let n = self.tty.console_output(&mut buf);
            if n == 0 {
                break;
            }
            send(&buf[..n]);
        }
    }
    fn print(&mut self, pid: i32, bytes: &[u8]) {
        assert_eq!(
            self.tty
                .write(pid, &self.handle, bytes, 0, &mut self.signals),
            Ok(bytes.len())
        );
        self.flush();
    }
    fn line(&mut self, pid: i32, out: &mut [u8]) -> usize {
        loop {
            match self.tty.read(pid, &self.handle, out, 0, &mut self.signals) {
                Ok(n) => return n,
                Err(Error::Block { .. }) => {
                    self.tty.console_input(&[receive()], 0, &mut self.signals);
                    self.flush();
                }
                _ => panic!(),
            }
        }
    }
    fn foreground(&mut self, group: i32) {
        self.tty
            .ioctl(
                SHELL,
                &mut self.handle,
                TIOCSPGRP,
                &mut group.to_le_bytes(),
                0,
                &mut self.signals,
            )
            .unwrap();
    }
}

fn grep(c: &mut Console, files: &mut FdLayer<&mut Vfs>, fd: i32, pattern: &[u8], pipe: bool) -> u8 {
    let mut status = 1;
    let mut line = [0; 128];
    let mut len = 0;
    // A one-read lookahead identifies the actual final nonempty buffer at EOF.
    let mut chunk = [0; 14];
    let mut n = files.read(fd, &mut chunk).unwrap().0;
    while n != 0 {
        let mut next = [0; 14];
        let count = files.read(fd, &mut next).unwrap().0;
        if cfg!(feature = "drop-tail") && pipe && count == 0 {
            break;
        }
        for &b in &chunk[..n] {
            line[len] = b;
            len += 1;
            if b == b'\n' {
                if line[..len].windows(pattern.len()).any(|w| w == pattern) {
                    c.print(SHELL, &line[..len]);
                    status = 0;
                }
                len = 0;
            }
        }
        chunk = next;
        n = count;
    }
    if len != 0 && line[..len].windows(pattern.len()).any(|w| w == pattern) {
        c.print(SHELL, &line[..len]);
        status = 0;
    }
    files.close(fd).unwrap();
    status
}

#[no_mangle]
extern "C" fn run() -> ! {
    let mut tty = Ttys::new();
    tty.jobs.spawn(1, 0).unwrap();
    tty.jobs.spawn(SHELL, 1).unwrap();
    tty.jobs.setsid(SHELL).unwrap();
    let handle = tty.open(SHELL, Dev::Console, OpenFlags::default()).unwrap();
    tty.jobs.set_stop_sigs(SHELL, true, true);
    let mut c = Console {
        tty,
        handle,
        signals: Delivery::default(),
    };
    let mut fs = Vfs::new();
    let mut proc = fs.new_proc();
    let mut files = FdLayer::new(&mut fs, 32);
    let mut status = 0;
    let mut input = [0; 128];
    loop {
        c.print(SHELL, b"$ ");
        let n = c.line(SHELL, &mut input);
        let cmd = input[..n].strip_suffix(b"\n").unwrap();
        let mut args = [&[][..]; 8];
        let mut k = 0;
        for word in cmd.split(|&b| b == b' ') {
            args[k] = word;
            k += 1;
        }
        status = match &args[..k] {
            [b"mkdir", path] => {
                files.vfs().mkdir(&mut proc, AT_FDCWD, path, 0o755).unwrap();
                0
            }
            [b"echo", value, b">", path] => {
                let fd = files
                    .open(path, O_CREAT | O_TRUNC | O_WRONLY, 0o644)
                    .unwrap();
                assert_eq!(files.write(fd, value).unwrap().0, value.len());
                assert_eq!(files.write(fd, b"\n").unwrap().0, 1);
                files.close(fd).unwrap();
                0
            }
            [b"ls", b"-1", dir] => {
                files
                    .vfs()
                    .for_each_entry(&proc, dir, |name, _| {
                        c.print(SHELL, name);
                        c.print(SHELL, b"\n");
                    })
                    .unwrap();
                0
            }
            [b"cat", a, b, b"|", b"grep", pattern] => {
                let (r, w) = files.pipe().unwrap();
                for path in [a, b] {
                    let fd = files.open(path, O_RDONLY, 0).unwrap();
                    let mut buf = [0; 16];
                    loop {
                        let sz = files.read(fd, &mut buf).unwrap().0;
                        if sz == 0 {
                            break;
                        }
                        assert_eq!(files.write(w, &buf[..sz]).unwrap().0, sz);
                    }
                    files.close(fd).unwrap();
                }
                files.close(w).unwrap();
                grep(&mut c, &mut files, r, pattern, true)
            }
            [b"grep", pattern, path] => {
                let fd = files.open(path, O_RDONLY, 0).unwrap();
                grep(&mut c, &mut files, fd, pattern, false)
            }
            [b"cat", b"&"] => {
                c.tty.jobs.spawn(CAT, SHELL).unwrap();
                // The child restores default job-control dispositions before exec.
                c.tty.jobs.set_stop_sigs(CAT, false, false);
                c.tty.jobs.setpgid(SHELL, CAT, CAT).unwrap();
                assert_eq!(
                    c.tty.read(CAT, &c.handle, &mut input, 0, &mut c.signals),
                    Err(Error::Restart)
                );
                assert_eq!(c.signals.0.take(), Some((CAT, SIGTTIN)));
                c.print(SHELL, b"[1] stopped cat\n");
                0
            }
            [b"fg"] => {
                c.foreground(CAT);
                loop {
                    let n = c.line(CAT, &mut input);
                    if n == 0 {
                        break;
                    }
                    c.print(CAT, &input[..n]);
                }
                c.foreground(SHELL);
                c.tty.jobs.exit(CAT);
                0
            }
            [b"echo", b"$?"] => {
                c.print(SHELL, &[b'0' + status, b'\n']);
                0
            }
            [b"exit", b"0"] => {
                files.exit();
                fs.exit_proc(&mut proc);
                assert_eq!(fs.live_open_files(), 0);
                assert!(c.signals.0.is_none());
                send(b"I05 PROBE END\n");
                break;
            }
            _ => {
                send(b"T0 UNSUPPORTED 1 shell_exec\n");
                break;
            }
        };
    }
    loop {
        core::hint::spin_loop()
    }
}
