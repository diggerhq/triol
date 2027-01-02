//! Uniform type identifiers used by the pasteboard: the public names AppKit
//! exports, their conformance, legacy pasteboard type names and file extensions.
//!
//! The identifiers and the legacy names are public interface facts (AppKit's
//! `NSPasteboardType*` constants and Apple's published UTI list). The table is a
//! small original subset; Y04 (LaunchServices and type identifiers, PR #271) owns
//! the full type database and declared types. Unknown types conform only to
//! themselves (and dynamic types to nothing else).

/// `NSPasteboardTypeString`.
pub const STRING: &str = "public.utf8-plain-text";
pub const UTF16_TEXT: &str = "public.utf16-plain-text";
pub const PLAIN_TEXT: &str = "public.plain-text";
pub const TEXT: &str = "public.text";
pub const RTF: &str = "public.rtf";
pub const HTML: &str = "public.html";
pub const PDF: &str = "com.adobe.pdf";
pub const DATA: &str = "public.data";
pub const CONTENT: &str = "public.content";
pub const ITEM: &str = "public.item";
pub const IMAGE: &str = "public.image";
/// `NSPasteboardTypePNG`.
pub const PNG: &str = "public.png";
/// `NSPasteboardTypeTIFF`.
pub const TIFF: &str = "public.tiff";
pub const JPEG: &str = "public.jpeg";
/// `NSPasteboardTypeURL`.
pub const URL: &str = "public.url";
/// `NSPasteboardTypeFileURL`.
pub const FILE_URL: &str = "public.file-url";
pub const FOLDER: &str = "public.folder";
pub const DIRECTORY: &str = "public.directory";
/// File promise types (`NSFilePromiseProvider`, `kPasteboardTypeFileURLPromise`,
/// `kPasteboardTypeFilePromiseContent`).
pub const PROMISED_FILE_URL: &str = "com.apple.pasteboard.promised-file-url";
pub const PROMISED_FILE_CONTENT_TYPE: &str = "com.apple.pasteboard.promised-file-content-type";

/// Legacy names (`NSStringPboardType` etc.) and the UTI each stands for.
/// `NSFilenamesPboardType` has no single UTI: it is synthesized from the file URLs
/// of all items (see `Pasteboard::data_for_type`).
pub const LEGACY: &[(&str, &str)] = &[
    ("NSStringPboardType", STRING),
    ("NSTIFFPboardType", TIFF),
    ("NSPDFPboardType", PDF),
    ("NSRTFPboardType", RTF),
    ("NSHTMLPboardType", HTML),
    ("Apple URL pasteboard type", URL),
    ("Apple PNG pasteboard type", PNG),
];
pub const LEGACY_FILENAMES: &str = "NSFilenamesPboardType";

/// Direct parents in the conformance graph.
const PARENTS: &[(&str, &[&str])] = &[
    (STRING, &[PLAIN_TEXT]),
    (UTF16_TEXT, &[PLAIN_TEXT]),
    (PLAIN_TEXT, &[TEXT]),
    (RTF, &[TEXT]),
    (HTML, &[TEXT]),
    (TEXT, &[DATA, CONTENT]),
    (PDF, &[DATA, CONTENT]),
    (IMAGE, &[DATA, CONTENT]),
    (PNG, &[IMAGE]),
    (TIFF, &[IMAGE]),
    (JPEG, &[IMAGE]),
    (FILE_URL, &[URL]),
    (URL, &[DATA]),
    (FOLDER, &[DIRECTORY]),
    (DIRECTORY, &[ITEM]),
    (DATA, &[ITEM]),
    (CONTENT, &[]),
    (ITEM, &[]),
];

fn parents(ty: &str) -> &'static [&'static str] {
    PARENTS
        .iter()
        .find(|(t, _)| *t == ty)
        .map(|(_, p)| *p)
        .unwrap_or(&[])
}

/// `UTTypeConformsTo`: reflexive and transitive over the table. The graph is a
/// DAG of fixed depth (at most 6), so the recursion is bounded.
pub fn conforms_to(ty: &str, to: &str) -> bool {
    if ty == to {
        return true;
    }
    parents(ty).iter().any(|p| conforms_to(p, to))
}

/// The UTI a legacy pasteboard name stands for, or the name itself.
pub fn canonical(ty: &str) -> &str {
    LEGACY
        .iter()
        .find(|(l, _)| *l == ty)
        .map(|(_, u)| *u)
        .unwrap_or(ty)
}

/// The legacy name a reader may also ask for, if any.
pub fn legacy_name(uti: &str) -> Option<&'static str> {
    LEGACY.iter().find(|(_, u)| *u == uti).map(|(l, _)| *l)
}

/// UTI for a filename extension (case-insensitive), `public.data` if unknown.
pub fn from_extension(ext: &str) -> &'static str {
    const EXT: &[(&str, &str)] = &[
        ("txt", STRING),
        ("text", STRING),
        ("rtf", RTF),
        ("html", HTML),
        ("htm", HTML),
        ("pdf", PDF),
        ("png", PNG),
        ("tif", TIFF),
        ("tiff", TIFF),
        ("jpg", JPEG),
        ("jpeg", JPEG),
    ];
    EXT.iter()
        .find(|(e, _)| e.eq_ignore_ascii_case(ext))
        .map(|(_, u)| *u)
        .unwrap_or(DATA)
}

/// A pasteboard type name is non-empty printable ASCII with no `/` at the
/// start (reserved by the item encoding) and at most 128 bytes.
pub fn valid_type(ty: &str) -> bool {
    !ty.is_empty()
        && ty.len() <= 128
        && !ty.starts_with(crate::pasteboard::ITEM_PREFIX)
        && ty.bytes().all(|b| (0x20..0x7f).contains(&b))
}
