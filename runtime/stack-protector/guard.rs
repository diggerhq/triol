#![no_std]
#![forbid(unsafe_code)]

use tirol_commpage::entropy::{getentropy, Source};

#[derive(Debug, PartialEq)]
pub enum Refusal {
    AlreadyInitialized,
    EntropyUnavailable,
    ZeroGuard,
}

/// Call once on the resolved libSystem word in a fresh, exclusively held
/// address space after fixups. On any error discard the launch before entry.
pub fn initialize(slot: &mut u64, source: &mut impl Source, present: bool) -> Result<(), Refusal> {
    if *slot != 0 {
        return Err(Refusal::AlreadyInitialized);
    }
    let mut bytes = [0; 8];
    getentropy(source, present, bytes.len(), |data| {
        bytes.copy_from_slice(data);
        Ok(())
    })
    .map_err(|_| Refusal::EntropyUnavailable)?;
    let guard = u64::from_le_bytes(bytes);
    if guard == 0 {
        return Err(Refusal::ZeroGuard);
    }
    *slot = guard;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tirol_commpage::entropy::Absent;

    struct Counter(u64);
    impl Source for Counter {
        fn next(&mut self) -> Option<u64> {
            let word = self.0;
            self.0 += 1;
            Some(word)
        }
    }

    #[test]
    fn refuses_missing_failed_or_zero_entropy() {
        let mut slot = 0;
        for present in [false, true] {
            assert_eq!(
                initialize(&mut slot, &mut Absent, present),
                Err(Refusal::EntropyUnavailable)
            );
            assert_eq!(slot, 0);
        }
        assert_eq!(
            initialize(&mut slot, &mut Counter(0), true),
            Err(Refusal::ZeroGuard)
        );
        assert_eq!(slot, 0);
    }

    #[test]
    fn one_draw_per_process() {
        let mut src = Counter(0x123456789abcdef0);
        let mut a = 0;
        let mut b = 0;
        initialize(&mut a, &mut src, true).unwrap();
        assert_eq!(
            initialize(&mut a, &mut src, true),
            Err(Refusal::AlreadyInitialized)
        );
        initialize(&mut b, &mut src, true).unwrap();
        assert_eq!((a, b), (0x123456789abcdef0, 0x123456789abcdef1));
    }
}
