//! Test-only EL1 bridge. No simulated input or terminal processing.
#![no_std]
use tirol_tty::{Error, Handle, Signals, Ttys};

struct Console {
    tty: Ttys,
    handle: Handle,
    tick: u64,
}
static mut CONSOLE: Option<Console> = None;

extern "C" {
    fn uart_read() -> u8;
    fn uart_write(byte: u8);
    fn fatal() -> !;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { fatal() }
}

#[derive(Default)]
struct Pending(Option<i32>);
impl Signals for Pending {
    fn signal_pgrp(&mut self, pg: i32, sig: u8) {
        assert_eq!(sig, tirol_tty::consts::SIGINT);
        assert!(self.0.replace(pg).is_none());
    }
    fn signal_pid(&mut self, _: i32, _: u8) {
        panic!()
    }
}

impl Console {
    fn new() -> Self {
        let mut tty = Ttys::new();
        tty.jobs.spawn(1, 0).unwrap();
        tty.jobs.spawn(10, 1).unwrap();
        tty.jobs.setsid(10).unwrap();
        let handle = tty.stdio(10).unwrap();
        tty.jobs.set_stop_sigs(10, false, true);
        Self {
            tty,
            handle,
            tick: 0,
        }
    }
    fn drain(&mut self) {
        let mut out = [0; 128];
        loop {
            let n = self.tty.console_output(&mut out);
            if n == 0 {
                return;
            }
            for &b in &out[..n] {
                // PL011 callbacks use only MMIO, never re-enter this bridge.
                unsafe { uart_write(b) };
            }
        }
    }
}

// Safety: single CPU, synchronous traps only, no re-entry. C passes an
// exclusive initialized EL1 staging buffer of len bytes, even for ioctl.
#[no_mangle]
unsafe extern "C" fn console(pid: i32, nr: u32, arg: u32, ptr: *mut u8, len: usize) -> i32 {
    let c = (&mut *(&raw mut CONSOLE)).get_or_insert_with(Console::new);
    let buf = core::slice::from_raw_parts_mut(ptr, len);
    let mut signals = Pending::default();
    let mut result = 0;
    c.tick += 1;
    match nr {
        2 => c.tty.jobs.spawn(20, pid).unwrap(),
        81 => result = c.tty.jobs.getpgid(pid).unwrap(),
        82 => c.tty.jobs.setpgid(pid, 20, arg as i32).unwrap(),
        54 => c
            .tty
            .ioctl(pid, &mut c.handle, arg, buf, c.tick, &mut signals)
            .unwrap(),
        4 => {
            result = c
                .tty
                .write(pid, &c.handle, buf, c.tick, &mut signals)
                .unwrap() as i32
        }
        3 => loop {
            match c.tty.read(pid, &c.handle, buf, c.tick, &mut signals) {
                Ok(n) => {
                    result = n as i32;
                    break;
                }
                Err(Error::Block { .. }) => {}
                Err(_) => panic!(),
            }
            c.tick += 1;
            c.tty.console_input(&[uart_read()], c.tick, &mut signals);
            c.drain();
            if let Some(pg) = signals.0.take() {
                // Both groups are singletons. Never let a hit on the waiting
                // shell (or on an unknown group) become a successful wait.
                if c.tty.jobs.getpgid(10).unwrap() == pg {
                    return -10;
                }
                assert_eq!(pid, 20);
                assert_eq!(c.tty.jobs.getpgid(pid).unwrap(), pg);
                c.tty.jobs.exit(pid);
                return -20;
            }
        },
        _ => panic!(),
    }
    assert!(signals.0.is_none());
    c.drain();
    result
}
