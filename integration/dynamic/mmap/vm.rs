// Proposed F02 handoff for an existing ASID. Only this initially vacant
// window is managed by F02. Never give fixed replacement access to loader pages.
impl<const P: usize> Vm<P> {
    pub fn attach(space: AddressSpace<P>) -> Self {
        let mut profile = crate::layout::MACOS_ARM64_16K;
        let size = profile.page_size();
        assert_eq!(space.granule().size(), size);
        // C06 slide A puts dyld at the default F02 base.
        profile.mmap_base = 0x4_0000_0000;
        profile.pagezero_end = profile.mmap_base;
        profile.user_max = profile.mmap_base + P as u64 * size;
        for i in 0..P {
            let va = profile.mmap_base + i as u64 * size;
            assert_eq!(
                space.probe(va, tirol_memory::Access::Read),
                tirol_memory::Probe::Unmapped
            );
        }
        Self {
            space,
            profile,
            tags: [None; P],
            stats: Stats::default(),
        }
    }

    pub fn detach(self) -> AddressSpace<P> {
        self.space
    }
}
