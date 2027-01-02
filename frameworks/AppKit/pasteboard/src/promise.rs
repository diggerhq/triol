//! File promises: `NSFilePromiseProvider` (source) and `NSFilePromiseReceiver`
//! (destination), across processes.
//!
//! The source puts two types on an item: the promised file's content type
//! (eager) and `com.apple.pasteboard.promised-file-url` (promised). The receiver
//! sets the paste location (a directory) and reads the promised URL; the pboard
//! service then asks the source, which writes the file into that directory and
//! answers with its `file://` URL.
//!
//! The paste location needs two service calls that Y03 v0 does not have (see
//! `service.rs`). Without them the receiver traps as
//! `T0 UNSUPPORTED <launch> pb_paste_location`.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::pasteboard::{file_path, file_url, Item, Pasteboard, Provider, Request};
use crate::service::{Pboard, PB_OK, PB_UNSUPPORTED};
use crate::{unsupported, uti, Error, Host};

/// `NSFilePromiseProviderDelegate`, in the source process.
pub trait PromiseWriter {
    /// `filePromiseProvider:fileNameForType:`. A plain name, no `/`.
    fn file_name(&mut self, file_type: &str) -> String;
    /// `filePromiseProvider:writePromiseToURL:completionHandler:`: write the file
    /// at `path` (inside the receiver's directory). `false` on failure.
    fn write(&mut self, path: &str) -> bool;
}

/// `NSFilePromiseProvider`.
pub struct FilePromiseProvider {
    file_type: String,
    writer: Box<dyn PromiseWriter>,
}

impl FilePromiseProvider {
    /// An item that promises one file of `file_type`.
    pub fn item(file_type: &str, writer: Box<dyn PromiseWriter>) -> Item {
        let mut it = Item::new();
        it.set_string(uti::PROMISED_FILE_CONTENT_TYPE, file_type);
        it.set_provider(
            Box::new(FilePromiseProvider {
                file_type: file_type.to_string(),
                writer,
            }),
            &[uti::PROMISED_FILE_URL],
        );
        it
    }
}

impl Provider for FilePromiseProvider {
    fn provide(&mut self, req: &Request) -> Option<Vec<u8>> {
        if req.ty != uti::PROMISED_FILE_URL {
            return None;
        }
        let dir = file_path(req.paste_location?)?;
        let name = self.writer.file_name(&self.file_type);
        if name.is_empty() || name.contains('/') || name == "." || name == ".." {
            return None;
        }
        let mut path = dir.trim_end_matches('/').to_string();
        path.push('/');
        path.push_str(&name);
        if !self.writer.write(&path) {
            return None;
        }
        file_url(&path).map(String::into_bytes)
    }
}

/// `NSFilePromiseReceiver.fileTypes` for item `index`: the promised content
/// type, or `None` if the item promises no file.
pub fn promised_file_type<S: Pboard, H: Host>(
    pb: &mut Pasteboard<S, H>,
    index: usize,
) -> Result<Option<String>, Error> {
    let items = pb.items()?;
    let Some(it) = items.iter().find(|i| i.index == index) else {
        return Ok(None);
    };
    if !it.types.iter().any(|t| t == uti::PROMISED_FILE_URL) {
        return Ok(None);
    }
    Ok(pb
        .data_for_item(index, uti::PROMISED_FILE_CONTENT_TYPE)?
        .and_then(|d| String::from_utf8(d).ok()))
}

/// `receivePromisedFilesAtDestination:options:operationQueue:reader:` for one
/// item: the path of the written file, `None` if the item promises no file or
/// the source could not write it (an empty answer). The returned path is
/// checked to be directly inside `dest_dir`.
pub fn receive_promised_file<S: Pboard, H: Host>(
    pb: &mut Pasteboard<S, H>,
    index: usize,
    dest_dir: &str,
) -> Result<Option<String>, Error> {
    let dir_url = file_url(dest_dir).ok_or(Error::Invalid("destination"))?;
    if promised_file_type(pb, index)?.is_none() {
        return Ok(None);
    }
    let change = pb.change_count()?;
    let name = pb.name().as_bytes().to_vec();
    let s = pb
        .service()
        .set_paste_location(&name, change, dir_url.as_bytes())
        .map_err(Error::Transport)?;
    if s == PB_UNSUPPORTED {
        return Err(unsupported(pb.host(), "pb_paste_location"));
    }
    if s != PB_OK {
        return Err(Error::Status(s));
    }
    let Some(d) = pb.data_for_item(index, uti::PROMISED_FILE_URL)? else {
        return Ok(None);
    };
    if d.is_empty() {
        return Ok(None);
    }
    let url = String::from_utf8(d).map_err(|_| Error::Invalid("url"))?;
    let path = file_path(&url).ok_or(Error::Invalid("url"))?;
    let (parent, leaf) = path.rsplit_once('/').ok_or(Error::Invalid("url"))?;
    if parent != dest_dir.trim_end_matches('/') || leaf.is_empty() {
        return Err(Error::Invalid("promised file outside destination"));
    }
    Ok(Some(path))
}
