//! U08 portable controller. Hosts supply canonical identities and enforce file rights.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;

pub type DocumentId = u64;
pub const MAX_RECENT: usize = 10;
pub const MAX_OPEN: usize = 128;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Panel {
    Open,
    Save,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    Denied,
    ReadOnly,
    Missing,
    InUse,
    Limit,
    Io,
}
#[derive(Debug, PartialEq, Eq)]
pub struct NSAlert {
    pub operation: Panel,
    pub target: Option<String>,
    pub cause: Error,
}
impl NSAlert {
    pub fn message(&self) -> &'static str {
        match (self.operation, self.cause) {
            (Panel::Save, Error::ReadOnly) => {
                "The document could not be saved because the file is read-only."
            }
            (_, Error::Denied) => "You do not have permission to access this file.",
            (Panel::Open, _) => "The document could not be opened.",
            (Panel::Save, _) => "The document could not be saved.",
        }
    }
}

/// An opaque grant travels with its target. Dropping it releases the host lease.
pub struct Selection<G> {
    pub path: String,
    pub grant: Option<G>,
}

/// Bind one host to one application. Sandboxed panels must use the external
/// powerbox. Authenticate replies and validate subject, identity and rights
/// on *every* read/replace. A failed replace must leave the file untouched.
pub trait Host {
    type Grant;
    fn sandboxed(&self) -> bool;
    fn panel(&mut self, kind: Panel) -> Result<Option<Selection<Self::Grant>>, Error>;
    fn read(&mut self, file: &Selection<Self::Grant>, limit: usize) -> Result<Vec<u8>, Error>;
    fn replace(&mut self, file: &Selection<Self::Grant>, bytes: &[u8]) -> Result<(), Error>;
    fn present(&mut self, alert: NSAlert);
    /// Emit T0 UNSUPPORTED <launch> <what> and stop the guest operation.
    fn unsupported(&mut self, what: &'static str) -> !;
}

pub struct NSDocument<G> {
    file: Option<Selection<G>>,
    bytes: Vec<u8>,
    dirty: bool,
}
impl<G> NSDocument<G> {
    pub fn path(&self) -> Option<&str> {
        self.file.as_ref().map(|f| f.path.as_str())
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveResult {
    Saved,
    Cancelled,
    Unchanged,
    NeedsTarget,
}

pub struct NSDocumentController<H: Host> {
    host: H,
    documents: BTreeMap<DocumentId, NSDocument<H::Grant>>,
    next: DocumentId,
    recent: Vec<String>,
}

impl<H: Host> NSDocumentController<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            documents: BTreeMap::new(),
            next: 1,
            recent: Vec::new(),
        }
    }
    pub fn recent(&self) -> &[String] {
        &self.recent
    }
    pub fn document(&self, id: DocumentId) -> Result<&NSDocument<H::Grant>, Error> {
        self.documents.get(&id).ok_or(Error::Missing)
    }
    fn remember(&mut self, path: String) {
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }
    fn find(&self, path: &str) -> Option<DocumentId> {
        self.documents
            .iter()
            .find_map(|(&id, doc)| (doc.path() == Some(path)).then_some(id))
    }
    fn insert(
        &mut self,
        file: Option<Selection<H::Grant>>,
        bytes: Vec<u8>,
    ) -> Result<DocumentId, Error> {
        if self.documents.len() >= MAX_OPEN || bytes.len() > MAX_BYTES {
            return Err(Error::Limit);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(Error::Limit)?;
        self.documents.insert(
            id,
            NSDocument {
                file,
                bytes,
                dirty: false,
            },
        );
        Ok(id)
    }
    pub fn untitled(&mut self) -> Result<DocumentId, Error> {
        self.insert(None, Vec::new())
    }
    pub fn edit(&mut self, id: DocumentId, bytes: Vec<u8>) -> Result<(), Error> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::Limit);
        }
        let doc = self.documents.get_mut(&id).ok_or(Error::Missing)?;
        if bytes != doc.bytes {
            doc.bytes = bytes;
            doc.dirty = true;
        }
        Ok(())
    }
    pub fn close(&mut self, id: DocumentId, discard: bool) -> Result<(), Error> {
        if self.document(id)?.dirty && !discard {
            return Err(Error::InUse);
        }
        self.documents.remove(&id);
        Ok(())
    }
    fn choose(&mut self, kind: Panel) -> Result<Option<Selection<H::Grant>>, Error> {
        let Some(file) = self.host.panel(kind)? else {
            return Ok(None);
        };
        if self.host.sandboxed() && file.grant.is_none() {
            return Err(Error::Denied);
        }
        if !file.path.starts_with('/')
            || file.path.len() > 4096
            || file.path[1..]
                .split('/')
                .any(|s| matches!(s, "" | "." | "..") || s.contains('\0'))
        {
            return Err(Error::Denied);
        }
        Ok(Some(file))
    }
    fn alert(&mut self, operation: Panel, target: Option<String>, cause: Error) -> Error {
        self.host.present(NSAlert {
            operation,
            target,
            cause,
        });
        cause
    }
    /// Cancellation returns None. Reopening never discards dirty contents.
    pub fn open(&mut self) -> Result<Option<DocumentId>, Error> {
        let Some(file) = self
            .choose(Panel::Open)
            .map_err(|e| self.alert(Panel::Open, None, e))?
        else {
            return Ok(None);
        };
        let path = file.path.clone();
        let id = match self.find(&path) {
            Some(id) => id,
            None => self
                .host
                .read(&file, MAX_BYTES)
                .and_then(|bytes| self.insert(Some(file), bytes))
                .map_err(|e| self.alert(Panel::Open, Some(path.clone()), e))?,
        };
        self.remember(path);
        Ok(Some(id))
    }
    pub fn save(&mut self, id: DocumentId) -> Result<SaveResult, Error> {
        if self.document(id)?.file.is_none() {
            return self.save_as(id);
        }
        self.write(id, None, true)
    }
    pub fn save_as(&mut self, id: DocumentId) -> Result<SaveResult, Error> {
        self.document(id)?;
        let Some(file) = self
            .choose(Panel::Save)
            .map_err(|e| self.alert(Panel::Save, None, e))?
        else {
            return Ok(SaveResult::Cancelled);
        };
        self.write(id, Some(file), true)
    }
    /// Called on a host timer tick. Never prompt for a destination.
    pub fn autosave(&mut self, id: DocumentId) -> Result<SaveResult, Error> {
        let doc = self.document(id)?;
        if !doc.dirty {
            return Ok(SaveResult::Unchanged);
        }
        if doc.file.is_none() {
            return Ok(SaveResult::NeedsTarget);
        }
        self.write(id, None, false)
    }
    fn write(
        &mut self,
        id: DocumentId,
        selected: Option<Selection<H::Grant>>,
        explicit: bool,
    ) -> Result<SaveResult, Error> {
        if let Some(file) = &selected {
            if self.find(&file.path).is_some_and(|owner| owner != id) {
                return Err(self.alert(Panel::Save, Some(file.path.clone()), Error::InUse));
            }
        }
        let doc = self.documents.get_mut(&id).ok_or(Error::Missing)?;
        let target = selected
            .as_ref()
            .or(doc.file.as_ref())
            .ok_or(Error::Missing)?;
        let path = target.path.clone();
        if let Err(e) = self.host.replace(target, &doc.bytes) {
            return Err(self.alert(Panel::Save, Some(path), e));
        }
        if selected.is_some() {
            doc.file = selected;
        }
        doc.dirty = false;
        if explicit {
            self.remember(path);
        }
        Ok(SaveResult::Saved)
    }
    pub fn unsupported_selector(&mut self) -> ! {
        self.host.unsupported("appkit_document")
    }
}
