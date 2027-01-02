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
    if version < 0x402000 {
        return Err(Error::Unsupported("Vulkan 1.2 instance"));
    }
    let page = Page { read, version };
    page.query(
        g,
        64,
        24,
        &[
            0, 1, // vkCreateInstance with reply
            1, 0, 1, 0, 0, 0, // VkInstanceCreateInfo, no chain or flags
            1, 0, 0, 0, 0, // VkApplicationInfo
            0, 0, 0, 0, 0, 0, 0x402000, // unnamed application and engine, Vulkan 1.2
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
    if api < 0x402000 || timeline == 0 {
        return Err(Error::Unsupported("Vulkan 1.2 timeline semaphore"));
    }
    submit(&page, g)?;
    page.query(g, 2304, 4, &[1, 1, INSTANCE, 0, 0, 0])?; // vkDestroyInstance
    page.expect(2304, &[1])?;
    Ok((api, kind, timeline))
}

// Queue family zero on the software renderer. Require graphics support
// before requesting its first queue. All handles here are guest IDs.
fn submit<T: Transport>(page: &Page<'_>, g: &mut Gpu<T>) -> Result<(), Error> {
    const LOGICAL: u32 = 102;
    const QUEUE: u32 = 103;
    const SEM: u32 = 104;
    page.query(g, 2944, 48, &[7, 1, DEVICE, 0, 1, 0, 1, 1, 0])?;
    page.expect(2944, &[7, 1, 0, 1, 1, 0])?;
    if page.word(2968) & 1 == 0 || page.word(2972) == 0 {
        return Err(Error::Unsupported("graphics queue"));
    }
    #[rustfmt::skip]
    let create_device = [
        11, 1, DEVICE, 0, // vkCreateDevice
        1, 0, 3, 1, 0, TIMELINE, 0, 0, 1, // enable timeline semaphore
        0, 1, 1, 0, // flags and one queue create info
        2, 0, 0, 0, 0, 1, 1, 0, 1.0f32.to_bits(), // family 0, priority 1
        0, 0, 0, 0, 0, 0, 0, 0, // no layers, extensions or legacy features
        0, 0, 1, 0, LOGICAL, 0, // default allocator, output
    ];
    page.query(g, 3024, 24, &create_device)?;
    page.expect(3024, &[11, 0, 1, 0, LOGICAL, 0])?;
    #[rustfmt::skip]
    let get_queue = [
        155, 1, LOGICAL, 0, // vkGetDeviceQueue2
        1, 0, 1_000_145_003, 1, 0, // VkDeviceQueueInfo2
        1_000_384_005, 0, 0, 1, // Venus renderer ring index 1
        0, 0, 0, 1, 0, QUEUE, 0, // flags, family, index, output
    ];
    page.query(g, 3072, 20, &get_queue)?;
    page.expect(3072, &[155, 1, 0, QUEUE, 0])?;
    #[rustfmt::skip]
    let create_semaphore = [
        40, 1, LOGICAL, 0, 1, 0, 9, 1, 0, // vkCreateSemaphore
        1_000_207_002, 0, 0, 1, 0, 0, // timeline, initial value zero
        0, 0, 0, 1, 0, SEM, 0,
    ];
    page.query(g, 3120, 24, &create_semaphore)?;
    page.expect(3120, &[40, 0, 1, 0, SEM, 0])?;
    let counter = [172, 1, LOGICAL, 0, SEM, 0, 1, 0]; // vkGetSemaphoreCounterValue
    page.query(g, 3168, 24, &counter)?;
    page.expect(3168, &[172, 0, 1, 0, 0, 0])?;
    let signal = if cfg!(feature = "wrong-signal") { 6 } else { 7 };
    #[rustfmt::skip]
    let queue_submit = [
        18, 1, QUEUE, 0, 1, 1, 0, 4, 1, 0, // vkQueueSubmit, one VkSubmitInfo
        1_000_207_003, 0, 0, // VkTimelineSemaphoreSubmitInfo
        0, 0, 0, 1, 1, 0, signal, 0, // one signal value
        0, 0, 0, 0, 0, 0, 0, 0, // no waits or command buffers
        1, 1, 0, SEM, 0, 0, 0, // signal SEM, no fence
    ];
    page.query(g, 3216, 8, &queue_submit)?;
    page.expect(3216, &[18, 0])?;

    // Submission can finish after the reply. Keep each observation in
    // a separate slot for QMP. Last marker ends at byte 4076 of 4096.
    let mut observed = false;
    for slot in 0..15 {
        let start = 3360 + slot * 48;
        page.query(g, start, 24, &counter)?;
        page.expect(start, &[172, 0, 1, 0])?;
        page.expect(start + 20, &[0])?;
        match page.word(start + 16) {
            0 => continue,
            7 => {
                observed = true;
                break;
            }
            value => return Err(Error::Unexpected(value)),
        }
    }
    if !observed {
        return Err(Error::Timeout);
    }
    page.query(g, 3296, 4, &[41, 1, LOGICAL, 0, SEM, 0, 0, 0])?;
    page.expect(3296, &[41])?;
    page.query(g, 3328, 4, &[12, 1, LOGICAL, 0, 0, 0])?;
    page.expect(3328, &[12])
}
