//! Fixed-capacity ring. No allocation.

#[derive(Clone, Debug)]
pub struct Ring<T: Copy + Default, const N: usize> {
    buf: [T; N],
    head: usize,
    len: usize,
}

impl<T: Copy + Default, const N: usize> Default for Ring<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default, const N: usize> Ring<T, N> {
    pub fn new() -> Self {
        Ring {
            buf: [T::default(); N],
            head: 0,
            len: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn space(&self) -> usize {
        N - self.len
    }
    /// Appends `c`; false (and nothing stored) when full.
    pub fn push(&mut self, c: T) -> bool {
        if self.len == N {
            return false;
        }
        self.buf[(self.head + self.len) % N] = c;
        self.len += 1;
        true
    }
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let c = self.buf[self.head];
        self.head = (self.head + 1) % N;
        self.len -= 1;
        Some(c)
    }
    /// Removes and returns the last element.
    pub fn unpush(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        Some(self.buf[(self.head + self.len) % N])
    }
    pub fn get(&self, i: usize) -> Option<T> {
        (i < self.len).then(|| self.buf[(self.head + i) % N])
    }
    pub fn front(&self) -> Option<T> {
        self.get(0)
    }
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}
