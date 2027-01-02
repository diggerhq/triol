#![forbid(unsafe_code)]
use files::{FileManager, FileUrl};
use std::{fs, io::ErrorKind, path::Path};

#[test]
fn absolute_file_url() {
    let path = Path::new("/tmp/café #1%?.txt");
    let url = FileUrl::new(path).unwrap();
    assert_eq!(url.path(), path);
    assert_eq!(url.absolute_string(), "file:///tmp/caf%C3%A9%20%231%25%3F.txt");
    for bad in ["relative", "/nul\0byte"] {
        assert_eq!(FileUrl::new(Path::new(bad)).unwrap_err().kind(), ErrorKind::InvalidInput);
    }
}

#[test]
fn private_reference_round_trip() {
    let dir = FileUrl::new(Path::new(&std::env::var_os("FIXTURE").unwrap())).unwrap();
    FileManager::create_directory(&dir).unwrap();
    let file = FileUrl::new(&dir.path().join("one #")).unwrap();
    fs::write(file.path(), b"a\0b").unwrap();
    let token = file.path_reference();
    let resolved = FileUrl::resolve_reference(&token).unwrap();
    assert_eq!(resolved, file);
    assert!(FileManager::exists(&resolved).unwrap());
    assert_eq!(FileManager::contents(&resolved).unwrap(), b"a\0b");
    assert_eq!(FileUrl::resolve_reference(b"garbage").unwrap_err().kind(), ErrorKind::InvalidInput);
    fs::rename(file.path(), dir.path().join("two")).unwrap();
    assert!(!FileManager::exists(&resolved).unwrap());
    assert_eq!(FileUrl::resolve_reference(&token).unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(FileManager::contents(&resolved).unwrap_err().raw_os_error(), Some(2));
}
