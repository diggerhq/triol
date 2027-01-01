//! String-level path helpers. No file system access.

use alloc::format;
use alloc::string::String;

/// Directory part: everything before the last '/', or "/" for a top-level path, or "." when
/// there is no '/'.
pub fn dirname(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) => "/",
        Some(i) => &p[..i],
        None => ".",
    }
}

/// Last path component.
pub fn leaf(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

/// `dir` + "/" + `rest`, without doubling the separator.
pub fn join(dir: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches('/');
    if dir.ends_with('/') {
        format!("{dir}{rest}")
    } else {
        format!("{dir}/{rest}")
    }
}

/// dyld's framework partial path: for `.../Name.framework/...` whose leaf is `Name` (or
/// `Name_<suffix>`), the path from `Name.framework/` on. `None` for non-framework paths.
pub fn framework_partial_path(p: &str) -> Option<&str> {
    let name = leaf(p);
    let mut start = 0usize;
    let mut found = None;
    for comp in p.split('/') {
        if let Some(fw) = comp.strip_suffix(".framework") {
            if !fw.is_empty()
                && (name == fw || name.strip_prefix(fw).is_some_and(|s| s.starts_with('_')))
                && start + comp.len() < p.len()
            {
                found = Some(start);
            }
        }
        start += comp.len() + 1;
    }
    found.map(|s| &p[s..])
}

/// DYLD_IMAGE_SUFFIX applied to a path: inserted before a trailing ".dylib", else appended.
pub fn with_suffix(p: &str, suffix: &str) -> String {
    match p.strip_suffix(".dylib") {
        Some(stem) if !leaf(p).starts_with(".dylib") => format!("{stem}{suffix}.dylib"),
        _ => format!("{p}{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_paths() {
        assert_eq!(
            framework_partial_path("/System/Library/Frameworks/Kit.framework/Versions/A/Kit"),
            Some("Kit.framework/Versions/A/Kit")
        );
        assert_eq!(
            framework_partial_path("@rpath/Kit.framework/Kit"),
            Some("Kit.framework/Kit")
        );
        assert_eq!(
            framework_partial_path("/F/Kit.framework/Kit_debug"),
            Some("Kit.framework/Kit_debug")
        );
        assert_eq!(framework_partial_path("/F/Kit.framework/Other"), None);
        assert_eq!(framework_partial_path("/usr/lib/libz.dylib"), None);
        assert_eq!(framework_partial_path("/F/Kit.framework"), None);
        // Nested: the innermost framework whose name matches the leaf wins.
        assert_eq!(
            framework_partial_path("/F/U.framework/Frameworks/S.framework/Versions/A/S"),
            Some("S.framework/Versions/A/S")
        );
    }

    #[test]
    fn suffixes() {
        assert_eq!(
            with_suffix("/usr/lib/libq.dylib", "_debug"),
            "/usr/lib/libq_debug.dylib"
        );
        assert_eq!(
            with_suffix("/F/K.framework/K", "_debug"),
            "/F/K.framework/K_debug"
        );
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("/a/b/c"), "/a/b");
        assert_eq!(join("/a/", "/b"), "/a/b");
    }
}
