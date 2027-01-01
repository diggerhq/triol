//! One error type for every layer. Each variant is a class a caller can act on; the
//! `&'static str` says which check failed (stable, used by the test vectors).

/// Why an image, volume, bundle or executable was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A real format or feature outside the supported subset (compression, encryption,
    /// binary plists, journals, extents overflow, ...). Never treated as success.
    Unsupported(&'static str),
    /// Structure that cannot be a valid instance of the format (bad magic, bad tree).
    Malformed(&'static str),
    /// A length, offset, count or range that disagrees with another or leaves its container.
    Size(&'static str),
    /// A path that could leave the bundle or volume: `..`, `/`, empty names, symbolic links.
    Escape(&'static str),
    /// A property list that is not well formed, or lacks a required key of the right type.
    Plist(&'static str),
    /// A name that is not there.
    NotFound(&'static str),
    /// The executable holds no slice this profile can run (thin arm64, not arm64e).
    NoSlice(&'static str),
    /// A checksum recorded in the image does not match its data.
    Checksum(&'static str),
    /// A caller buffer is too small for the object (a capacity, not a format fault).
    Capacity(&'static str),
}

impl Error {
    /// Upper-case class for a T0 `FAULT` record.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Unsupported(_) => "PKG_UNSUPPORTED",
            Error::Malformed(_) => "PKG_MALFORMED",
            Error::Size(_) => "PKG_SIZE",
            Error::Escape(_) => "PKG_ESCAPE",
            Error::Plist(_) => "PKG_PLIST",
            Error::NotFound(_) => "PKG_NOT_FOUND",
            Error::NoSlice(_) => "PKG_NO_SLICE",
            Error::Checksum(_) => "PKG_CHECKSUM",
            Error::Capacity(_) => "PKG_CAPACITY",
        }
    }

    /// The check that failed.
    pub fn detail(&self) -> &'static str {
        match *self {
            Error::Unsupported(d)
            | Error::Malformed(d)
            | Error::Size(d)
            | Error::Escape(d)
            | Error::Plist(d)
            | Error::NotFound(d)
            | Error::NoSlice(d)
            | Error::Checksum(d)
            | Error::Capacity(d) => d,
        }
    }
}

pub type Result<T> = core::result::Result<T, Error>;
