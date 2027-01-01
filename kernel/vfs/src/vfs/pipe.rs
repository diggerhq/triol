//! Anonymous pipes use one unlinked node and exactly two open descriptions.
//! Descriptor aliases retain their description, so refs == 1 means the other
//! endpoint is gone. The final close frees all blocks via normal node cleanup.
use super::*;

impl Vfs {
    /// Atomically install the read and write ends in the lowest two free slots.
    pub fn pipe(&mut self, p: &mut Proc) -> Result<(i32, i32)> {
        let r = Self::free_fd(p, 0)?;
        let w = Self::free_fd(p, r + 1)?;
        let mut free = self.ofds.iter().enumerate().filter(|(_, o)| o.refs == 0);
        let (ri, _) = free.next().ok_or(Errno::ENFILE)?;
        let (wi, _) = free.next().ok_or(Errno::ENFILE)?;
        const BLOCKS: usize = PIPE_CAPACITY / BLOCK;
        const {
            assert!(
                PIPE_CAPACITY % BLOCK == 0
                    && BLOCKS <= FILE_BLOCKS
                    && PIPE_CAPACITY <= u16::MAX as usize
            );
        }
        if self.used.iter().filter(|b| !**b).count() < BLOCKS {
            return err(Errno::ENOSPC);
        }
        let id = self.alloc_node(Kind::File, 0o600)?;
        let node = &mut self.nodes[id as usize];
        node.pipe_head = Some(0);
        node.refs = 2;
        let blocks = self.used.iter_mut().enumerate().filter(|(_, b)| !**b);
        for (slot, (index, used)) in node.blocks[..BLOCKS].iter_mut().zip(blocks) {
            *slot = index as u16;
            *used = true;
        }
        for (fd, i, flags) in [(r, ri, O_RDONLY), (w, wi, O_WRONLY)] {
            self.ofds[i] = Ofd {
                node: id,
                flags,
                offset: 0,
                refs: 1,
            };
            p.fds[fd] = Slot::File {
                ofd: i as u16,
                cloexec: false,
            };
        }
        Ok((r as i32, w as i32))
    }

    pub fn is_pipe(&self, p: &Proc, fd: i32) -> bool {
        self.file_node(p, fd)
            .is_ok_and(|n| self.node(n).pipe_head.is_some())
    }

    fn pipe_reader(&self, p: &Proc, fd: i32) -> Result<(NodeId, usize)> {
        let o = self.ofds[self.ofd_index(p, fd)?];
        if !o.readable() {
            return err(Errno::EBADF);
        }
        let head = self.node(o.node).pipe_head.ok_or(Errno::EINVAL)?;
        Ok((o.node, head as usize))
    }

    /// Stage a read without removing bytes. The caller serializes this through
    /// copyout and consume, skipping consume on a failed copyout.
    pub fn pipe_peek(&self, p: &Proc, fd: i32, buf: &mut [u8]) -> Result<usize> {
        let (id, head) = self.pipe_reader(p, fd)?;
        let node = self.node(id);
        if buf.len() > i32::MAX as usize {
            return err(Errno::EINVAL);
        }
        if !buf.is_empty() && node.size == 0 && node.refs == 2 {
            return err(Errno::EAGAIN);
        }
        let count = buf.len().min(node.size as usize);
        for (i, byte) in buf[..count].iter_mut().enumerate() {
            let pos = (head + i) % PIPE_CAPACITY;
            *byte = self.data[node.blocks[pos / BLOCK] as usize][pos % BLOCK];
        }
        Ok(count)
    }

    /// Commit only the bytes successfully copied to the reader.
    pub fn pipe_consume(&mut self, p: &Proc, fd: i32, count: usize) -> Result<()> {
        let (id, head) = self.pipe_reader(p, fd)?;
        let node = &mut self.nodes[id as usize];
        if count > node.size as usize {
            return err(Errno::EINVAL);
        }
        node.pipe_head = Some(((head + count) % PIPE_CAPACITY) as u16);
        node.size -= count as u64;
        Ok(())
    }

    pub(super) fn pipe_write(&mut self, o: Ofd, src: &[u8]) -> Result<usize> {
        if !o.writable() {
            return err(Errno::EBADF);
        }
        if src.len() > i32::MAX as usize {
            return err(Errno::EINVAL);
        }
        if src.is_empty() {
            return Ok(0);
        }
        let node = &mut self.nodes[o.node as usize];
        if node.refs == 1 {
            return err(Errno::EPIPE);
        }
        let space = PIPE_CAPACITY - node.size as usize;
        // Match the atomic write limit used by kernel/process.
        if space == 0 || (src.len() <= PIPE_BUF && src.len() > space) {
            return err(Errno::EAGAIN);
        }
        let tail = node.pipe_head.ok_or(Errno::EINVAL)? as usize + node.size as usize;
        let count = space.min(src.len());
        for (i, byte) in src[..count].iter().enumerate() {
            let pos = (tail + i) % PIPE_CAPACITY;
            self.data[node.blocks[pos / BLOCK] as usize][pos % BLOCK] = *byte;
        }
        node.size += count as u64;
        Ok(count)
    }
}
