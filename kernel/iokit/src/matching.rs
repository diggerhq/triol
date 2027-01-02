//! Matching dictionaries (what `IOServiceMatching` and friends build), read from
//! OSSerializeBinary. Supported keys: `IOProviderClass`, `IONameMatch` (one string),
//! `IOPropertyMatch` (a dictionary of scalars) and `IORegistryEntryID`. Any other key
//! is refused as unsupported rather than ignored, so a caller never gets a wider match
//! than it asked for.
use crate::osser::{Item, ReadErr, Reader, Value};
use crate::registry::{Node, NODES};
use crate::wire::*;

pub const MAX_PROPS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar<'a> {
    Text(&'a [u8]),
    Data(&'a [u8]),
    Num(u64),
    Bool(bool),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Matching<'a> {
    pub provider_class: Option<&'a [u8]>,
    pub name: Option<&'a [u8]>,
    pub entry_id: Option<u64>,
    pub props: [Option<(&'a [u8], Scalar<'a>)>; MAX_PROPS],
}

fn scalar<'a>(it: &Item<'a>) -> Result<Scalar<'a>, ReadErr> {
    match it.ty {
        OSS_STRING | OSS_SYMBOL => Ok(Scalar::Text(it.text().ok_or(ReadErr::Malformed)?)),
        OSS_DATA => Ok(Scalar::Data(it.bytes)),
        OSS_NUMBER => Ok(Scalar::Num(it.number().ok_or(ReadErr::Malformed)?)),
        OSS_BOOLEAN => Ok(Scalar::Bool(it.len != 0)),
        OSS_DICTIONARY | OSS_ARRAY => Err(ReadErr::Unsupported("iokit_match_nested")),
        _ => Err(ReadErr::Malformed),
    }
}

fn key<'a>(r: &mut Reader<'a>) -> Result<&'a [u8], ReadErr> {
    let k = r.item()?;
    match k.ty {
        OSS_SYMBOL | OSS_STRING if !k.end => k.text().ok_or(ReadErr::Malformed),
        _ => Err(ReadErr::Malformed),
    }
}

/// Parse a whole matching stream. Not a dictionary, or trailing bytes: `Malformed`.
pub fn parse(b: &[u8]) -> Result<Matching<'_>, ReadErr> {
    let mut r = Reader::new(b)?;
    let top = r.item()?;
    if top.ty != OSS_DICTIONARY || !top.end {
        return Err(ReadErr::Malformed);
    }
    let mut m = Matching::default();
    let mut np = 0;
    for i in 0..top.len {
        let k = key(&mut r)?;
        let last = i + 1 == top.len;
        if k == KEY_PROPERTY_MATCH {
            let d = r.item()?;
            if d.ty != OSS_DICTIONARY || d.end != last {
                return Err(ReadErr::Unsupported("iokit_match_property"));
            }
            for j in 0..d.len {
                let pk = key(&mut r)?;
                let v = r.item()?;
                if v.end != (j + 1 == d.len) {
                    return Err(ReadErr::Malformed);
                }
                if np == MAX_PROPS {
                    return Err(ReadErr::Unsupported("iokit_match_too_many"));
                }
                m.props[np] = Some((pk, scalar(&v)?));
                np += 1;
            }
            if d.len == 0 {
                return Err(ReadErr::Malformed);
            }
            continue;
        }
        let v = r.item()?;
        if v.end != last {
            return Err(ReadErr::Malformed);
        }
        let s = scalar(&v)?;
        match (k, s) {
            (KEY_PROVIDER_CLASS, Scalar::Text(t)) => m.provider_class = Some(t),
            (KEY_NAME_MATCH, Scalar::Text(t)) => m.name = Some(t),
            (KEY_REGISTRY_ENTRY_ID, Scalar::Num(n)) => m.entry_id = Some(n),
            (KEY_PROVIDER_CLASS | KEY_NAME_MATCH | KEY_REGISTRY_ENTRY_ID, _) => {
                return Err(ReadErr::Malformed)
            }
            _ => return Err(ReadErr::Unsupported("iokit_match_key")),
        }
    }
    if top.len == 0 || !r.at_end() {
        return Err(ReadErr::Malformed);
    }
    Ok(m)
}

fn prop_equal(v: &Value, s: &Scalar) -> bool {
    match (v, s) {
        (Value::Str(a), Scalar::Text(b)) => a.as_bytes() == *b,
        (Value::Data(a), Scalar::Data(b)) => a == b,
        (Value::Num { v, .. }, Scalar::Num(b)) => v == b,
        (Value::Bool(a), Scalar::Bool(b)) => a == b,
        _ => false,
    }
}

impl Matching<'_> {
    /// Passive match of one registry node. Only IOService nodes match.
    pub fn matches(&self, n: &Node) -> bool {
        if !n.is_service() {
            return false;
        }
        let class = self.provider_class.unwrap_or(b"IOService");
        n.conforms_to(class)
            && self.name.is_none_or(|nm| n.name.as_bytes() == nm)
            && self.entry_id.is_none_or(|id| n.entry_id == id)
            && self
                .props
                .iter()
                .flatten()
                .all(|(k, s)| n.prop(k).is_some_and(|v| prop_equal(v, s)))
    }

    /// Matching node ids in registry order into `out`; returns the count.
    pub fn collect(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        for (i, node) in NODES.iter().enumerate() {
            if self.matches(node) && n < out.len() {
                out[n] = i as u8;
                n += 1;
            }
        }
        n
    }
}
