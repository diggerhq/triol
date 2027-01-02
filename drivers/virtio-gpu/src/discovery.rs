//! One-shot Venus discovery in the MMU-off harness. Offsets are in the
//! shared page created by venus_version. Handles are guest-chosen 64-bit IDs.
use tirol_virtio_gpu::{
    gpu::{Error, Gpu},
    proto::Enc,
    transport::Transport,
};

const INSTANCE: u32 = 100;
const DEVICE: u32 = 101;
const FEATURES: u32 = 1_000_059_000;
const TIMELINE: u32 = 1_000_207_000;

struct Page<'a> {
    read: &'a dyn Fn(usize) -> u32,
    version: u32,
}

impl Page<'_> {
    fn word(&self, offset: u32) -> u32 {
        assert!(offset < 4096 && offset % 4 == 0);
        (self.read)(offset as usize / 4)
    }

    fn expect(&self, offset: u32, words: &[u32]) -> Result<(), Error> {
        for (i, &expected) in words.iter().enumerate() {
            let actual = self.word(offset + i as u32 * 4);
            if actual != expected {
                return Err(Error::Unexpected(actual));
            }
        }
        Ok(())
    }

    // Each command gets a separate region. A later version reply marks the
    // end of synchronous decoding, even for commands returning zero. This
    // does not fence GPU work.
    fn query<T: Transport>(
        &self,
        g: &mut Gpu<T>,
        start: u32,
        len: u32,
        cmd: &[u32],
    ) -> Result<(), Error> {
        let end = start
            .checked_add(len)
            .filter(|&v| v <= 4096 - 20)
            .ok_or(Error::Range)?;
        self.expect(end, &[0; 5])?;
        let mut bytes = [0u8; 256];
        let mut e = Enc::new(&mut bytes);
        let select = |offset, size| [178, 0, 1, 0, 11, offset, 0, size, 0];
        for &word in select(start, len)
            .iter()
            .chain(cmd)
            .chain(&select(end, 20))
            .chain(&[137, 1, 1, 0])
        {
            e.u32(word)?;
        }
        let n = e.len();
        g.submit_3d(1, &bytes[..n])?;
        for _ in 0..10_000_000 {
            if self.word(end + 16) != 0 {
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                return self.expect(end, &[137, 0, 1, 0, self.version]);
            }
            core::hint::spin_loop();
        }
        Err(Error::Timeout)
    }
}

pub fn probe<T: Transport>(
    g: &mut Gpu<T>,
    read: &dyn Fn(usize) -> u32,
    version: u32,
) -> Result<(u32, u32, u32), Error> {
    let page = Page { read, version };
    page.query(
        g,
        64,
        24,
        &[
            0, 1, // vkCreateInstance with reply
            1, 0, 1, 0, 0, 0, // VkInstanceCreateInfo, no chain or flags
            1, 0, 0, 0, 0, // VkApplicationInfo
            0, 0, 0, 0, 0, 0, 0x401000, // unnamed application and engine, Vulkan 1.1
            0, 0, 0, 0, 0, 0, // no layers or extensions
            0, 0, 1, 0, INSTANCE, 0, // default allocator and output handle
        ],
    )?;
    page.expect(64, &[0, 0, 1, 0, INSTANCE, 0])?;

    // Request one physical device. More may exist (VK_INCOMPLETE).
    page.query(g, 128, 36, &[2, 1, INSTANCE, 0, 1, 0, 1, 1, 0, DEVICE, 0])?;
    let result = page.word(132);
    if !matches!(result, 0 | 5) {
        return Err(Error::Unexpected(result));
    }
    page.expect(128, &[2, result, 1, 0, 1, 1, 0, DEVICE, 0])?;

    // vkGetPhysicalDeviceProperties. Only consume the fixed prefix.
    page.query(g, 192, 2048, &[6, 1, DEVICE, 0, 1, 0])?;
    page.expect(192, &[6, 1, 0])?;
    let api = page.word(204);
    let kind = page.word(220);
    if api >> 22 != 1 || kind > 4 {
        return Err(Error::Range);
    }
    page.expect(224, &[256, 0])?;

    // vkGetPhysicalDeviceFeatures2 with a timeline semaphore feature chain.
    page.query(
        g,
        2368,
        512,
        &[147, 1, DEVICE, 0, 1, 0, FEATURES, 1, 0, TIMELINE, 0, 0],
    )?;
    page.expect(2368, &[147, 1, 0, FEATURES, 1, 0, TIMELINE, 0, 0])?;
    let timeline = page.word(2404);
    if timeline > 1 {
        return Err(Error::Unexpected(timeline));
    }
    page.query(g, 2304, 4, &[1, 1, INSTANCE, 0, 0, 0])?; // vkDestroyInstance
    page.expect(2304, &[1])?;
    Ok((api, kind, timeline))
}
