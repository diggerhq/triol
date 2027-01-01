//! Tirol user clients: what `IOServiceOpen` + `IOConnectCallMethod` reach. One is
//! implemented: the display client (type 0), selector 0 = get mode. Every other type or
//! selector is an unimplemented entry point and reports `T0 UNSUPPORTED`.
use crate::registry::{Node, DISPLAY_FOURCC, DISPLAY_HEIGHT, DISPLAY_WIDTH};
use crate::what::What;
use crate::wire::*;

/// The display user client (registry `user_client` value 0).
pub const DISPLAY_CLIENT: u32 = 0;
/// Display selector 0: scalar outputs width, height, bytes per row, fourcc.
pub const DISPLAY_GET_MODE: u32 = 0;
pub const DISPLAY_MODE_SCALARS: usize = 4;

/// Class chain reported for an open connection (`IOObjectGetClass`, `IOObjectConformsTo`).
pub const CLASSES: &[&str] = &[
    "TirolDisplayUserClient",
    "IOUserClient",
    "IOService",
    "IORegistryEntry",
    "OSObject",
];

/// Whether `node` accepts `IOServiceOpen` with `connect_type`. `Err` carries the IOReturn
/// and, for an unimplemented entry point, its label.
pub fn open(node: &Node, connect_type: u32) -> Result<u32, (i32, What)> {
    match node.user_client {
        None => Err((
            KIO_RETURN_UNSUPPORTED,
            What::new("iokit_open_").with(node.name),
        )),
        Some(DISPLAY_CLIENT) if connect_type == 0 => Ok(DISPLAY_CLIENT),
        Some(_) => Err((
            KIO_RETURN_UNSUPPORTED,
            What::num("iokit_open_type_", connect_type as u64),
        )),
    }
}

/// One `IOConnectCallMethod` with inline arguments only.
pub struct Call<'a> {
    pub selector: u32,
    /// Little-endian u64 scalars.
    pub scalar_in: &'a [u8],
    pub inband_in: &'a [u8],
    /// Capacity the caller gave for scalar outputs.
    pub scalar_out_max: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done {
        scalars: [u64; SCALAR_MAX],
        n: usize,
    },
    Failed(i32),
    Unsupported(What),
}

pub fn call(client: u32, c: &Call) -> Outcome {
    match (client, c.selector) {
        (DISPLAY_CLIENT, DISPLAY_GET_MODE) => {
            if !c.scalar_in.is_empty()
                || !c.inband_in.is_empty()
                || c.scalar_out_max < DISPLAY_MODE_SCALARS
            {
                return Outcome::Failed(KIO_RETURN_BAD_ARGUMENT);
            }
            let mut scalars = [0u64; SCALAR_MAX];
            scalars[..4].copy_from_slice(&[
                DISPLAY_WIDTH,
                DISPLAY_HEIGHT,
                DISPLAY_WIDTH * 4,
                DISPLAY_FOURCC,
            ]);
            Outcome::Done {
                scalars,
                n: DISPLAY_MODE_SCALARS,
            }
        }
        (_, sel) => Outcome::Unsupported(What::num("iokit_method_", sel as u64)),
    }
}
