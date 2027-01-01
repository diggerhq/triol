//! The read-only image store the resolver looks in: files (already read into `ImageInfo`) and
//! symlinks. Directories are implied by the paths below them.

use crate::image::ImageInfo;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub enum Entry<'a> {
    File(&'a ImageInfo),
    Link(&'a str),
    Dir,
}

pub trait Store {
    /// Looks up one absolute, already normalised path (no symlink following).
    fn entry(&self, path: &str) -> Option<Entry<'_>>;
}

#[derive(Clone, Debug)]
pub enum Node {
    File(ImageInfo),
    Link(String),
}

#[derive(Default, Clone, Debug)]
pub struct MemStore {
    nodes: BTreeMap<String, Node>,
}

impl MemStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: &str, node: Node) {
        self.nodes.insert(path.to_string(), node);
    }
}

impl Store for MemStore {
    fn entry(&self, path: &str) -> Option<Entry<'_>> {
        if path == "/" {
            return Some(Entry::Dir);
        }
        match self.nodes.get(path) {
            Some(Node::File(i)) => return Some(Entry::File(i)),
            Some(Node::Link(t)) => return Some(Entry::Link(t)),
            None => {}
        }
        let mut prefix = path.to_string();
        prefix.push('/');
        match self.nodes.range(prefix.clone()..).next() {
            Some((k, _)) if k.starts_with(&prefix) => Some(Entry::Dir),
            _ => None,
        }
    }
}

/// Maximum symlinks followed while resolving one path (the host's MAXSYMLINKS is 32).
pub const MAX_SYMLINKS: usize = 32;
/// Maximum resolved path length in bytes (PATH_MAX).
pub const MAX_PATH: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Miss {
    NoSuchFile,
    SymlinkLoop,
    PathTooLong,
}

/// Resolves an absolute path through the store's symlinks like realpath(3), returning the
/// canonical path and the file it names.
pub fn realpath<'s, S: Store + ?Sized>(
    store: &'s S,
    path: &str,
) -> Result<(String, &'s ImageInfo), Miss> {
    if !path.starts_with('/') {
        return Err(Miss::NoSuchFile);
    }
    let mut queue: VecDeque<String> = path.split('/').map(String::from).collect();
    let mut resolved: Vec<String> = Vec::new();
    let mut links = 0usize;
    let mut file: Option<&'s ImageInfo> = None;
    while let Some(c) = queue.pop_front() {
        if c.is_empty() || c == "." {
            continue;
        }
        if file.is_some() {
            // A file used as a directory.
            return Err(Miss::NoSuchFile);
        }
        if c == ".." {
            resolved.pop();
            continue;
        }
        resolved.push(c);
        let cur = absolute(&resolved);
        if cur.len() > MAX_PATH {
            return Err(Miss::PathTooLong);
        }
        match store.entry(&cur) {
            None => return Err(Miss::NoSuchFile),
            Some(Entry::Dir) => {}
            Some(Entry::File(i)) => file = Some(i),
            Some(Entry::Link(t)) => {
                links += 1;
                if links > MAX_SYMLINKS {
                    return Err(Miss::SymlinkLoop);
                }
                resolved.pop();
                if t.starts_with('/') {
                    resolved.clear();
                }
                for part in t.rsplit('/') {
                    queue.push_front(part.to_string());
                }
            }
        }
    }
    match file {
        Some(i) => Ok((absolute(&resolved), i)),
        None => Err(Miss::NoSuchFile),
    }
}

fn absolute(parts: &[String]) -> String {
    let mut s = String::new();
    for p in parts {
        s.push('/');
        s.push_str(p);
    }
    if s.is_empty() {
        s.push('/');
    }
    s
}
