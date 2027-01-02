//! Minimal XML property list reader for launchd job plists.
//!
//! Supports `dict`, `key`, `string`, `array`, `true`, `false` and `integer`, the five XML
//! entities, comments, the XML declaration and DOCTYPE. Anything else is an error, not
//! skipped. Limits: 64 KiB input, nesting depth 16, 1024 elements.

use alloc::string::String;
use alloc::vec::Vec;

pub const MAX_BYTES: usize = 64 * 1024;
pub const MAX_DEPTH: usize = 16;
pub const MAX_NODES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Dict(Vec<(String, Value)>),
    Array(Vec<Value>),
    String(String),
    Bool(bool),
    Integer(i64),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlistError {
    TooLarge,
    TooDeep,
    TooMany,
    NotUtf8,
    Syntax,
    DuplicateKey,
}

pub fn parse(bytes: &[u8]) -> Result<Value, PlistError> {
    if bytes.len() > MAX_BYTES {
        return Err(PlistError::TooLarge);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| PlistError::NotUtf8)?;
    let mut p = Parser {
        s: text,
        i: 0,
        nodes: 0,
    };
    p.skip_prolog()?;
    p.expect_open("plist")?;
    p.skip_ws_comments()?;
    let v = p.value(0)?;
    p.skip_ws_comments()?;
    p.expect_close("plist")?;
    p.skip_ws_comments()?;
    if p.i != p.s.len() {
        return Err(PlistError::Syntax);
    }
    Ok(v)
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
    nodes: usize,
}

enum Tag<'a> {
    Open(&'a str),
    Close(&'a str),
    Empty(&'a str),
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }

    fn skip_ws(&mut self) {
        let r = self.rest();
        self.i += r.len() - r.trim_start().len();
    }

    fn skip_ws_comments(&mut self) -> Result<(), PlistError> {
        loop {
            self.skip_ws();
            if self.rest().starts_with("<!--") {
                let end = self.rest().find("-->").ok_or(PlistError::Syntax)?;
                self.i += end + 3;
            } else {
                return Ok(());
            }
        }
    }

    fn skip_prolog(&mut self) -> Result<(), PlistError> {
        loop {
            self.skip_ws_comments()?;
            let r = self.rest();
            if r.starts_with("<?") {
                self.i += r.find("?>").ok_or(PlistError::Syntax)? + 2;
            } else if r.starts_with("<!DOCTYPE") {
                self.i += r.find('>').ok_or(PlistError::Syntax)? + 1;
            } else {
                return Ok(());
            }
        }
    }

    /// Reads one tag. Attributes are accepted only on `<plist>` and ignored.
    fn tag(&mut self) -> Result<Tag<'a>, PlistError> {
        let r = self.rest();
        if !r.starts_with('<') {
            return Err(PlistError::Syntax);
        }
        let end = r.find('>').ok_or(PlistError::Syntax)?;
        let inner = &r[1..end];
        self.i += end + 1;
        if let Some(name) = inner.strip_prefix('/') {
            return Ok(Tag::Close(name.trim_end()));
        }
        let (inner, empty) = match inner.strip_suffix('/') {
            Some(x) => (x.trim_end(), true),
            None => (inner, false),
        };
        let name = inner.split([' ', '\t', '\n', '\r']).next().unwrap_or("");
        if name.is_empty() || (name != "plist" && name.len() != inner.len()) {
            return Err(PlistError::Syntax);
        }
        Ok(if empty {
            Tag::Empty(name)
        } else {
            Tag::Open(name)
        })
    }

    fn expect_open(&mut self, want: &str) -> Result<(), PlistError> {
        match self.tag()? {
            Tag::Open(n) if n == want => Ok(()),
            _ => Err(PlistError::Syntax),
        }
    }

    fn expect_close(&mut self, want: &str) -> Result<(), PlistError> {
        match self.tag()? {
            Tag::Close(n) if n == want => Ok(()),
            _ => Err(PlistError::Syntax),
        }
    }

    fn text(&mut self, close: &str) -> Result<String, PlistError> {
        let r = self.rest();
        let end = r.find('<').ok_or(PlistError::Syntax)?;
        let raw = &r[..end];
        self.i += end;
        self.expect_close(close)?;
        unescape(raw)
    }

    fn value(&mut self, depth: usize) -> Result<Value, PlistError> {
        if depth >= MAX_DEPTH {
            return Err(PlistError::TooDeep);
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(PlistError::TooMany);
        }
        match self.tag()? {
            Tag::Empty("true") => Ok(Value::Bool(true)),
            Tag::Empty("false") => Ok(Value::Bool(false)),
            Tag::Empty("string") => Ok(Value::String(String::new())),
            Tag::Empty("dict") => Ok(Value::Dict(Vec::new())),
            Tag::Empty("array") => Ok(Value::Array(Vec::new())),
            Tag::Open("string") => Ok(Value::String(self.text("string")?)),
            Tag::Open("integer") => {
                let t = self.text("integer")?;
                let t = t.trim();
                let n = t.parse::<i64>().map_err(|_| PlistError::Syntax)?;
                Ok(Value::Integer(n))
            }
            Tag::Open("array") => {
                let mut items = Vec::new();
                loop {
                    self.skip_ws_comments()?;
                    if self.rest().starts_with("</") {
                        self.expect_close("array")?;
                        return Ok(Value::Array(items));
                    }
                    items.push(self.value(depth + 1)?);
                }
            }
            Tag::Open("dict") => {
                let mut items: Vec<(String, Value)> = Vec::new();
                loop {
                    self.skip_ws_comments()?;
                    if self.rest().starts_with("</") {
                        self.expect_close("dict")?;
                        return Ok(Value::Dict(items));
                    }
                    let key = match self.tag()? {
                        Tag::Open("key") => self.text("key")?,
                        _ => return Err(PlistError::Syntax),
                    };
                    if items.iter().any(|(k, _)| *k == key) {
                        return Err(PlistError::DuplicateKey);
                    }
                    self.skip_ws_comments()?;
                    let v = self.value(depth + 1)?;
                    items.push((key, v));
                }
            }
            _ => Err(PlistError::Syntax),
        }
    }
}

fn unescape(raw: &str) -> Result<String, PlistError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let semi = after.find(';').ok_or(PlistError::Syntax)?;
        out.push(match &after[..=semi] {
            "&amp;" => '&',
            "&lt;" => '<',
            "&gt;" => '>',
            "&quot;" => '"',
            "&apos;" => '\'',
            _ => return Err(PlistError::Syntax),
        });
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}
