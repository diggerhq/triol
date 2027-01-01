//! Linux host adapter (feature `host`): receives file descriptors over a Unix
//! socket and maps wl_shm pools with mmap. Declares the few libc functions it
//! needs itself instead of importing a crate.
//!
//! Unsafe code here is limited to four FFI calls (recvmsg, mmap, munmap,
//! close) and one copy out of a mapping. Invariants: a `MappedPool` owns its
//! fd and mapping exclusively and unmaps/closes them once on drop; reads are
//! bounds-checked against the mapped length before copying. The client may
//! write the memory concurrently (Wayland's contract is that it does not
//! while the buffer is attached); the copy is of plain bytes, so a racing
//! write tears pixels but cannot break memory safety. A client truncating
//! its memfd could still raise SIGBUS on read; the host harness accepts that
//! (weston guards with a SIGBUS handler, which X01 does not need for tests).

use std::ffi::c_void;
use std::io;
use std::os::fd::RawFd;

use crate::server::{Memory, PoolMem};

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}

#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    namelen: u32,
    iov: *mut IoVec,
    iovlen: usize,
    control: *mut c_void,
    controllen: usize,
    flags: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

pub const POLLIN: i16 = 0x1;
pub const POLLERR: i16 = 0x8;
pub const POLLHUP: i16 = 0x10;

extern "C" {
    fn recvmsg(fd: i32, msg: *mut MsgHdr, flags: i32) -> isize;
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64)
        -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn close(fd: i32) -> i32;
    fn poll(fds: *mut PollFd, n: u64, timeout: i32) -> i32;
}

const SOL_SOCKET: i32 = 1;
const SCM_RIGHTS: i32 = 1;
const MSG_CMSG_CLOEXEC: i32 = 0x4000_0000;
const PROT_READ: i32 = 1;
const MAP_SHARED: i32 = 1;
/// cmsghdr is {size_t len; int level; int type} = 16 bytes on 64-bit Linux.
const CMSG_HDR: usize = 16;

/// Reads bytes and any passed descriptors from a connected Unix socket.
/// Returns 0 bytes at end of stream.
pub fn recv_with_fds(fd: RawFd, buf: &mut [u8], fds: &mut Vec<RawFd>) -> io::Result<usize> {
    let mut ctl = [0u64; 32]; // 256 bytes, 8-aligned: room for 60 descriptors
    let mut iov = IoVec {
        base: buf.as_mut_ptr().cast(),
        len: buf.len(),
    };
    let mut msg = MsgHdr {
        name: std::ptr::null_mut(),
        namelen: 0,
        iov: &mut iov,
        iovlen: 1,
        control: ctl.as_mut_ptr().cast(),
        controllen: std::mem::size_of_val(&ctl),
        flags: 0,
    };
    // SAFETY: msg points at live, correctly sized buffers for the duration of the call.
    let n = unsafe { recvmsg(fd, &mut msg, MSG_CMSG_CLOEXEC) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    let ctl_bytes: &[u8] = bytemuck_u64(&ctl);
    let mut at = 0;
    while at + CMSG_HDR <= msg.controllen {
        let len = usize::from_ne_bytes(ctl_bytes[at..at + 8].try_into().unwrap());
        let level = i32::from_ne_bytes(ctl_bytes[at + 8..at + 12].try_into().unwrap());
        let ty = i32::from_ne_bytes(ctl_bytes[at + 12..at + 16].try_into().unwrap());
        if len < CMSG_HDR || at + len > msg.controllen {
            break;
        }
        if level == SOL_SOCKET && ty == SCM_RIGHTS {
            for c in ctl_bytes[at + CMSG_HDR..at + len].chunks_exact(4) {
                fds.push(i32::from_ne_bytes(c.try_into().unwrap()));
            }
        }
        at += (len + 7) & !7;
    }
    Ok(n as usize)
}

fn bytemuck_u64(v: &[u64; 32]) -> &[u8] {
    // SAFETY: u64 has no padding; the slice covers exactly the array's bytes.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

pub fn poll_fds(fds: &mut [PollFd], timeout_ms: i32) -> io::Result<usize> {
    // SAFETY: fds is a valid mutable slice of pollfd-layout structs.
    let n = unsafe { poll(fds.as_mut_ptr(), fds.len() as u64, timeout_ms) };
    if n < 0 {
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::Interrupted {
            return Ok(0);
        }
        return Err(e);
    }
    Ok(n as usize)
}

pub fn close_fd(fd: RawFd) {
    // SAFETY: the caller owns fd and never uses it again.
    unsafe {
        close(fd);
    }
}

struct MappedPool {
    fd: RawFd,
    ptr: *mut c_void,
    len: usize,
}

fn map_fd(fd: RawFd, len: usize) -> Option<*mut c_void> {
    // SAFETY: a fresh read-only shared mapping; the result is checked for MAP_FAILED.
    let p = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ, MAP_SHARED, fd, 0) };
    (p as isize != -1).then_some(p)
}

impl PoolMem for MappedPool {
    fn size(&self) -> usize {
        self.len
    }
    fn read(&self, offset: usize, out: &mut [u8]) -> bool {
        match offset.checked_add(out.len()) {
            Some(end) if end <= self.len => {
                // SAFETY: [offset, end) lies inside the live mapping (checked above).
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.ptr.cast::<u8>().add(offset),
                        out.as_mut_ptr(),
                        out.len(),
                    );
                }
                true
            }
            _ => false,
        }
    }
    fn resize(&mut self, size: usize) -> bool {
        let Some(p) = map_fd(self.fd, size) else {
            return false;
        };
        // SAFETY: the old mapping is ours and no reference into it outlives this call.
        unsafe {
            munmap(self.ptr, self.len);
        }
        self.ptr = p;
        self.len = size;
        true
    }
}

impl Drop for MappedPool {
    fn drop(&mut self) {
        // SAFETY: mapping and fd are owned exclusively by this pool.
        unsafe {
            munmap(self.ptr, self.len);
            close(self.fd);
        }
    }
}

/// wl_shm pools backed by mmap of the client's descriptor.
pub struct HostMemory;

impl Memory for HostMemory {
    fn map(&mut self, fd: i32, size: usize) -> Option<Box<dyn PoolMem>> {
        match map_fd(fd, size) {
            Some(ptr) => Some(Box::new(MappedPool { fd, ptr, len: size })),
            None => {
                close_fd(fd);
                None
            }
        }
    }
    fn close(&mut self, fd: i32) {
        close_fd(fd);
    }
}

/// Writes the visible pixels as a binary PPM (P6), the format QEMU's screendump uses.
pub fn ppm(data: &[u8], width: i32, height: i32, stride: i32) -> Vec<u8> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    for y in 0..height as usize {
        let row = &data[y * stride as usize..][..width as usize * 4];
        for px in row.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
    }
    out
}
