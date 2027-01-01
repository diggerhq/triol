//! H03: application bundles and disk images, read only.
//!
//! [`udif`] reads one unencrypted UDIF disk image format (raw and zero chunks, one
//! whole-disk partition), [`hfs`] one filesystem (HFS+ or HFSX, unjournaled, no
//! extents-overflow, compression or hard links), [`plist`] XML property lists, [`bundle`]
//! finds a `.app` and its executable, and [`macho`] picks the one slice this profile can run
//! (arm64, not arm64e). The selected slice bytes are returned unchanged for the normal loader.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod bundle;
mod bytes;
mod error;
pub mod hfs;
pub mod macho;
pub mod plist;
pub mod udif;

pub use bytes::{Crc32, Source};
pub use error::{Error, Result};

/// Open a UDIF image, its HFS+ volume and the application on it. `xml` is scratch for the
/// UDIF resource plist, `info` for Info.plist; `exe` receives the executable file.
pub fn open_image<'b>(
    img: &[u8],
    xml: &mut [u8],
    info: &mut [u8],
    exe: &'b mut [u8],
) -> Result<bundle::App<'b>> {
    let disk = udif::Udif::open(img, xml)?;
    let vol = hfs::Volume::open(&disk)?;
    bundle::open(&vol, info, exe)
}
