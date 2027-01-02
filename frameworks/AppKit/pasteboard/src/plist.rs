//! The one property list shape the pasteboard needs: an XML plist array of
//! strings (`NSFilenamesPboardType`). Original; follows the public XML plist DTD.

use alloc::string::String;
use alloc::vec::Vec;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<array>\n";
const TAIL: &str = "</array>\n</plist>\n";

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

pub fn write_strings(items: &[String]) -> Vec<u8> {
    let mut s = String::from(HEAD);
    for i in items {
        s.push_str("\t<string>");
        escape(i, &mut s);
        s.push_str("</string>\n");
    }
    s.push_str(TAIL);
    s.into_bytes()
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let (rep, n) = if rest.starts_with("&amp;") {
            ('&', 5)
        } else if rest.starts_with("&lt;") {
            ('<', 4)
        } else if rest.starts_with("&gt;") {
            ('>', 4)
        } else if rest.starts_with("&quot;") {
            ('"', 6)
        } else if rest.starts_with("&apos;") {
            ('\'', 6)
        } else {
            return None;
        };
        out.push(rep);
        rest = &rest[n..];
    }
    out.push_str(rest);
    Some(out)
}

/// Strings of a flat `<array>` of `<string>`s; `None` for anything else.
pub fn read_strings(bytes: &[u8]) -> Option<Vec<String>> {
    let s = core::str::from_utf8(bytes).ok()?;
    let body = &s[s.find("<array>")? + 7..s.rfind("</array>")?];
    let mut out = Vec::new();
    let mut rest = body.trim();
    while !rest.is_empty() {
        rest = rest.strip_prefix("<string>")?;
        let end = rest.find("</string>")?;
        out.push(unescape(&rest[..end])?);
        rest = rest[end + 9..].trim_start();
    }
    Some(out)
}
