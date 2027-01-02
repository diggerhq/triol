//! Per-process workq_kernreturn setup for the observed ARM64 v2 ABI.
//! Keep the decoder independent of the guest memory adapter.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DispatchOffsets {
    pub serial: u64,
    pub label: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupError {
    Invalid,
    Fault,
    Busy,
}

/// Read three little-endian words once. Return owned values only after
/// validating the entire record. Repeating an identical setup is harmless.
pub fn setup_dispatch(
    current: Option<DispatchOffsets>,
    addr: u64,
    size: u64,
    mut read: impl FnMut(u64) -> Option<u64>,
) -> Result<DispatchOffsets, SetupError> {
    if size != 24 {
        return Err(SetupError::Invalid);
    }
    addr.checked_add(23).ok_or(SetupError::Fault)?;
    let header = read(addr).ok_or(SetupError::Fault)?;
    let offsets = DispatchOffsets {
        serial: read(addr + 8).ok_or(SetupError::Fault)?,
        label: read(addr + 16).ok_or(SetupError::Fault)?,
    };
    // Low 32 bits are the version, high 32 bits are reserved flags.
    if header != 2 {
        return Err(SetupError::Invalid);
    }
    if current.is_some_and(|old| old != offsets) {
        return Err(SetupError::Busy);
    }
    Ok(offsets)
}
