// Minimal interface request for N04. No Rust spelling is contracted yet.
use files::{FileManager, FileUrl};

pub fn probe(root: &FileUrl) {
    let _ = FileManager::enumerator_at_url(root, 2); // skipsPackageDescendants
}
