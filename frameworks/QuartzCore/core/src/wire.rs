//! The commit record a client sends to the render server (v = 0).
//!
//! Little-endian, explicit fields, every length checked against a fixed maximum
//! before use. Layout:
//!
//! ```text
//! "CACM" u8 v=0  u64 seq  u64 txid  f64 commit_time  u32 nops  op*
//! op    := u8 tag, fields (see Op)
//! value := u8 tag, payload (see encode_value)
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use crate::anim::{AnimKind, Animation, CalcMode};
use crate::geom::{Point, Rect, Size, Transform3D};
use crate::layer::{LayerId, LayerKind, PathEl};
use crate::timing::{FillMode, MediaTiming, TimingFunction};
use crate::value::{Color, Prop, Value};

pub const MAGIC: &[u8; 4] = b"CACM";
pub const VERSION: u8 = 0;
pub const MAX_OPS: u32 = 65_536;
pub const MAX_LIST: u32 = 4_096;
pub const MAX_TEXT: u32 = 4_096;
pub const MAX_KEY: u32 = 128;
pub const MAX_IMAGE_DIM: u32 = 4_096;
pub const MAX_IMAGE_BYTES: u64 = 16 << 20;
pub const MAX_GROUP_DEPTH: u32 = 4;
/// Insert at the end (addSublayer:).
pub const APPEND: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Create {
        id: LayerId,
        kind: LayerKind,
    },
    Set {
        id: LayerId,
        prop: Prop,
        value: Value,
    },
    Insert {
        parent: LayerId,
        child: LayerId,
        index: u32,
    },
    Remove {
        child: LayerId,
    },
    Destroy {
        id: LayerId,
    },
    AddAnimation {
        id: LayerId,
        key: String,
        anim: Animation,
    },
    RemoveAnimation {
        id: LayerId,
        key: String,
    },
    RemoveAllAnimations {
        id: LayerId,
    },
    DefineImage {
        image: u32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    SetRoot {
        id: LayerId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub seq: u64,
    pub txid: u64,
    pub commit_time: f64,
    pub ops: Vec<Op>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    Truncated,
    BadMagic,
    BadVersion(u8),
    BadTag(&'static str, u32),
    Overflow(&'static str),
    BadFloat,
    BadUtf8,
    TooDeep,
    Trailing,
}

// ---------------------------------------------------------------- encoding

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn len(&mut self, n: usize) {
        self.u32(n as u32);
    }
    fn str(&mut self, s: &str) {
        self.len(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn point(&mut self, p: &Point) {
        self.f64(p.x);
        self.f64(p.y);
    }
    fn color(&mut self, c: &Color) {
        self.f64(c.r);
        self.f64(c.g);
        self.f64(c.b);
        self.f64(c.a);
    }
}

pub fn encode(c: &Commit) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.0.extend_from_slice(MAGIC);
    w.u8(VERSION);
    w.u64(c.seq);
    w.u64(c.txid);
    w.f64(c.commit_time);
    w.len(c.ops.len());
    for op in &c.ops {
        encode_op(&mut w, op);
    }
    w.0
}

fn encode_op(w: &mut W, op: &Op) {
    match op {
        Op::Create { id, kind } => {
            w.u8(1);
            w.u32(id.0);
            w.u8(*kind as u8);
        }
        Op::Set { id, prop, value } => {
            w.u8(2);
            w.u32(id.0);
            w.u16(*prop as u16);
            encode_value(w, value);
        }
        Op::Insert {
            parent,
            child,
            index,
        } => {
            w.u8(3);
            w.u32(parent.0);
            w.u32(child.0);
            w.u32(*index);
        }
        Op::Remove { child } => {
            w.u8(4);
            w.u32(child.0);
        }
        Op::Destroy { id } => {
            w.u8(5);
            w.u32(id.0);
        }
        Op::AddAnimation { id, key, anim } => {
            w.u8(6);
            w.u32(id.0);
            w.str(key);
            encode_anim(w, anim);
        }
        Op::RemoveAnimation { id, key } => {
            w.u8(7);
            w.u32(id.0);
            w.str(key);
        }
        Op::RemoveAllAnimations { id } => {
            w.u8(8);
            w.u32(id.0);
        }
        Op::DefineImage {
            image,
            width,
            height,
            rgba,
        } => {
            w.u8(9);
            w.u32(*image);
            w.u32(*width);
            w.u32(*height);
            w.0.extend_from_slice(rgba);
        }
        Op::SetRoot { id } => {
            w.u8(10);
            w.u32(id.0);
        }
    }
}

fn encode_value(w: &mut W, v: &Value) {
    match v {
        Value::Scalar(x) => {
            w.u8(1);
            w.f64(*x);
        }
        Value::Bool(b) => {
            w.u8(2);
            w.u8(*b as u8);
        }
        Value::Point(p) => {
            w.u8(3);
            w.point(p);
        }
        Value::Size(s) => {
            w.u8(4);
            w.f64(s.width);
            w.f64(s.height);
        }
        Value::Rect(r) => {
            w.u8(5);
            w.point(&r.origin);
            w.f64(r.size.width);
            w.f64(r.size.height);
        }
        Value::Color(c) => {
            w.u8(6);
            w.color(c);
        }
        Value::OptColor(c) => {
            w.u8(7);
            match c {
                Some(c) => {
                    w.u8(1);
                    w.color(c);
                }
                None => w.u8(0),
            }
        }
        Value::Transform(t) => {
            w.u8(8);
            for row in &t.m {
                for x in row {
                    w.f64(*x);
                }
            }
        }
        Value::Path(p) => {
            w.u8(9);
            match p {
                None => w.u8(0),
                Some(els) => {
                    w.u8(1);
                    w.len(els.len());
                    for e in els {
                        match e {
                            PathEl::Move(a) => {
                                w.u8(0);
                                w.point(a);
                            }
                            PathEl::Line(a) => {
                                w.u8(1);
                                w.point(a);
                            }
                            PathEl::Quad(a, b) => {
                                w.u8(2);
                                w.point(a);
                                w.point(b);
                            }
                            PathEl::Cubic(a, b, c) => {
                                w.u8(3);
                                w.point(a);
                                w.point(b);
                                w.point(c);
                            }
                            PathEl::Close => w.u8(4),
                        }
                    }
                }
            }
        }
        Value::Colors(cs) => {
            w.u8(10);
            w.len(cs.len());
            for c in cs {
                w.color(c);
            }
        }
        Value::Scalars(xs) => {
            w.u8(11);
            w.len(xs.len());
            for x in xs {
                w.f64(*x);
            }
        }
        Value::Image(i) => {
            w.u8(12);
            w.u32(*i);
        }
        Value::Text(s) => {
            w.u8(13);
            w.str(s);
        }
        Value::Enum(e) => {
            w.u8(14);
            w.u8(*e);
        }
    }
}

fn encode_timing(w: &mut W, t: &MediaTiming) {
    w.f64(t.begin_time);
    w.f64(t.duration);
    w.f64(t.speed);
    w.f64(t.time_offset);
    w.f64(t.repeat_count);
    w.f64(t.repeat_duration);
    w.u8(t.autoreverses as u8);
    w.u8(t.fill_mode as u8);
}

fn encode_fn(w: &mut W, f: &TimingFunction) {
    w.f64(f.c1.0);
    w.f64(f.c1.1);
    w.f64(f.c2.0);
    w.f64(f.c2.1);
}

fn encode_anim(w: &mut W, a: &Animation) {
    w.u8(match a.kind {
        AnimKind::Basic { .. } => 0,
        AnimKind::Keyframe { .. } => 1,
        AnimKind::Group { .. } => 2,
    });
    w.u16(a.key_path.map(|p| p as u16).unwrap_or(0));
    encode_timing(w, &a.timing);
    match &a.function {
        Some(f) => {
            w.u8(1);
            encode_fn(w, f);
        }
        None => w.u8(0),
    }
    w.u8(a.additive as u8 | (a.cumulative as u8) << 1 | (a.removed_on_completion as u8) << 2);
    match &a.kind {
        AnimKind::Basic { from, to, by } => {
            for v in [from, to, by] {
                match v {
                    Some(v) => {
                        w.u8(1);
                        encode_value(w, v);
                    }
                    None => w.u8(0),
                }
            }
        }
        AnimKind::Keyframe {
            values,
            key_times,
            calc,
            functions,
        } => {
            w.len(values.len());
            for v in values {
                encode_value(w, v);
            }
            w.len(key_times.len());
            for k in key_times {
                w.f64(*k);
            }
            w.u8(*calc as u8);
            w.len(functions.len());
            for f in functions {
                encode_fn(w, f);
            }
        }
        AnimKind::Group { children } => {
            w.len(children.len());
            for c in children {
                encode_anim(w, c);
            }
        }
    }
}

// ---------------------------------------------------------------- decoding

struct R<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let end = self.pos.checked_add(n).ok_or(WireError::Truncated)?;
        if end > self.b.len() {
            return Err(WireError::Truncated);
        }
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, WireError> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Result<u64, WireError> {
        let mut a = [0u8; 8];
        a.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(a))
    }
    fn f64(&mut self) -> Result<f64, WireError> {
        let v = f64::from_bits(self.u64()?);
        if v.is_nan() {
            return Err(WireError::BadFloat);
        }
        Ok(v)
    }
    fn bool(&mut self) -> Result<bool, WireError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            t => Err(WireError::BadTag("bool", t as u32)),
        }
    }
    fn count(&mut self, max: u32, what: &'static str) -> Result<usize, WireError> {
        let n = self.u32()?;
        if n > max {
            return Err(WireError::Overflow(what));
        }
        Ok(n as usize)
    }
    fn str(&mut self, max: u32, what: &'static str) -> Result<String, WireError> {
        let n = self.count(max, what)?;
        let s = self.take(n)?;
        core::str::from_utf8(s)
            .map(String::from)
            .map_err(|_| WireError::BadUtf8)
    }
    fn point(&mut self) -> Result<Point, WireError> {
        Ok(Point::new(self.f64()?, self.f64()?))
    }
    fn color(&mut self) -> Result<Color, WireError> {
        Ok(Color::rgba(
            self.f64()?,
            self.f64()?,
            self.f64()?,
            self.f64()?,
        ))
    }
    fn id(&mut self) -> Result<LayerId, WireError> {
        match self.u32()? {
            0 => Err(WireError::BadTag("layer id", 0)),
            v => Ok(LayerId(v)),
        }
    }
    fn prop(&mut self) -> Result<Prop, WireError> {
        let v = self.u16()?;
        Prop::from_wire(v).ok_or(WireError::BadTag("prop", v as u32))
    }
}

pub fn decode(b: &[u8]) -> Result<Commit, WireError> {
    let mut r = R { b, pos: 0 };
    if r.take(4)? != MAGIC {
        return Err(WireError::BadMagic);
    }
    let v = r.u8()?;
    if v != VERSION {
        return Err(WireError::BadVersion(v));
    }
    let seq = r.u64()?;
    let txid = r.u64()?;
    let commit_time = r.f64()?;
    let n = r.count(MAX_OPS, "ops")?;
    let mut ops = Vec::new();
    for _ in 0..n {
        ops.push(decode_op(&mut r)?);
    }
    if r.pos != b.len() {
        return Err(WireError::Trailing);
    }
    Ok(Commit {
        seq,
        txid,
        commit_time,
        ops,
    })
}

fn decode_op(r: &mut R) -> Result<Op, WireError> {
    Ok(match r.u8()? {
        1 => {
            let id = r.id()?;
            let k = r.u8()?;
            Op::Create {
                id,
                kind: LayerKind::from_wire(k).ok_or(WireError::BadTag("layer kind", k as u32))?,
            }
        }
        2 => Op::Set {
            id: r.id()?,
            prop: r.prop()?,
            value: decode_value(r)?,
        },
        3 => Op::Insert {
            parent: r.id()?,
            child: r.id()?,
            index: r.u32()?,
        },
        4 => Op::Remove { child: r.id()? },
        5 => Op::Destroy { id: r.id()? },
        6 => Op::AddAnimation {
            id: r.id()?,
            key: r.str(MAX_KEY, "animation key")?,
            anim: decode_anim(r, 0)?,
        },
        7 => Op::RemoveAnimation {
            id: r.id()?,
            key: r.str(MAX_KEY, "animation key")?,
        },
        8 => Op::RemoveAllAnimations { id: r.id()? },
        9 => {
            let image = r.u32()?;
            let width = r.u32()?;
            let height = r.u32()?;
            if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
                return Err(WireError::Overflow("image size"));
            }
            let bytes = width as u64 * height as u64 * 4;
            if bytes > MAX_IMAGE_BYTES {
                return Err(WireError::Overflow("image bytes"));
            }
            Op::DefineImage {
                image,
                width,
                height,
                rgba: r.take(bytes as usize)?.to_vec(),
            }
        }
        10 => Op::SetRoot { id: r.id()? },
        t => return Err(WireError::BadTag("op", t as u32)),
    })
}

fn decode_value(r: &mut R) -> Result<Value, WireError> {
    Ok(match r.u8()? {
        1 => Value::Scalar(r.f64()?),
        2 => Value::Bool(r.bool()?),
        3 => Value::Point(r.point()?),
        4 => Value::Size(Size::new(r.f64()?, r.f64()?)),
        5 => {
            let o = r.point()?;
            Value::Rect(Rect::new(o.x, o.y, r.f64()?, r.f64()?))
        }
        6 => Value::Color(r.color()?),
        7 => Value::OptColor(if r.bool()? { Some(r.color()?) } else { None }),
        8 => {
            let mut t = Transform3D::IDENTITY;
            for row in t.m.iter_mut() {
                for x in row.iter_mut() {
                    *x = r.f64()?;
                }
            }
            Value::Transform(t)
        }
        9 => {
            if !r.bool()? {
                Value::Path(None)
            } else {
                let n = r.count(MAX_LIST, "path elements")?;
                let mut els = Vec::new();
                for _ in 0..n {
                    els.push(match r.u8()? {
                        0 => PathEl::Move(r.point()?),
                        1 => PathEl::Line(r.point()?),
                        2 => PathEl::Quad(r.point()?, r.point()?),
                        3 => PathEl::Cubic(r.point()?, r.point()?, r.point()?),
                        4 => PathEl::Close,
                        t => return Err(WireError::BadTag("path element", t as u32)),
                    });
                }
                Value::Path(Some(els))
            }
        }
        10 => {
            let n = r.count(MAX_LIST, "colors")?;
            let mut v = Vec::new();
            for _ in 0..n {
                v.push(r.color()?);
            }
            Value::Colors(v)
        }
        11 => {
            let n = r.count(MAX_LIST, "scalars")?;
            let mut v = Vec::new();
            for _ in 0..n {
                v.push(r.f64()?);
            }
            Value::Scalars(v)
        }
        12 => Value::Image(r.u32()?),
        13 => Value::Text(r.str(MAX_TEXT, "text")?),
        14 => Value::Enum(r.u8()?),
        t => return Err(WireError::BadTag("value", t as u32)),
    })
}

fn decode_timing(r: &mut R) -> Result<MediaTiming, WireError> {
    let begin_time = r.f64()?;
    let duration = r.f64()?;
    let speed = r.f64()?;
    let time_offset = r.f64()?;
    let repeat_count = r.f64()?;
    let repeat_duration = r.f64()?;
    let autoreverses = r.bool()?;
    let f = r.u8()?;
    Ok(MediaTiming {
        begin_time,
        duration,
        speed,
        time_offset,
        repeat_count,
        repeat_duration,
        autoreverses,
        fill_mode: FillMode::from_wire(f).ok_or(WireError::BadTag("fill mode", f as u32))?,
    })
}

fn decode_fn(r: &mut R) -> Result<TimingFunction, WireError> {
    Ok(TimingFunction::new(r.f64()?, r.f64()?, r.f64()?, r.f64()?))
}

fn decode_anim(r: &mut R, depth: u32) -> Result<Animation, WireError> {
    if depth > MAX_GROUP_DEPTH {
        return Err(WireError::TooDeep);
    }
    let kind = r.u8()?;
    let kp = r.u16()?;
    let key_path = if kp == 0 {
        None
    } else {
        Some(Prop::from_wire(kp).ok_or(WireError::BadTag("prop", kp as u32))?)
    };
    let timing = decode_timing(r)?;
    let function = if r.bool()? { Some(decode_fn(r)?) } else { None };
    let flags = r.u8()?;
    if flags & !7 != 0 {
        return Err(WireError::BadTag("animation flags", flags as u32));
    }
    let kind = match kind {
        0 => {
            let mut vs = [None, None, None];
            for v in vs.iter_mut() {
                if r.bool()? {
                    *v = Some(decode_value(r)?);
                }
            }
            let [from, to, by] = vs;
            AnimKind::Basic { from, to, by }
        }
        1 => {
            let n = r.count(MAX_LIST, "keyframe values")?;
            let mut values = Vec::new();
            for _ in 0..n {
                values.push(decode_value(r)?);
            }
            let n = r.count(MAX_LIST, "key times")?;
            let mut key_times = Vec::new();
            for _ in 0..n {
                key_times.push(r.f64()?);
            }
            let c = r.u8()?;
            let calc =
                CalcMode::from_wire(c).ok_or(WireError::BadTag("calculation mode", c as u32))?;
            let n = r.count(MAX_LIST, "timing functions")?;
            let mut functions = Vec::new();
            for _ in 0..n {
                functions.push(decode_fn(r)?);
            }
            AnimKind::Keyframe {
                values,
                key_times,
                calc,
                functions,
            }
        }
        2 => {
            let n = r.count(MAX_LIST, "group children")?;
            let mut children = Vec::new();
            for _ in 0..n {
                children.push(decode_anim(r, depth + 1)?);
            }
            AnimKind::Group { children }
        }
        t => return Err(WireError::BadTag("animation kind", t as u32)),
    };
    if (kind_is_group(&kind)) != key_path.is_none() {
        return Err(WireError::BadTag("animation key path", kp as u32));
    }
    Ok(Animation {
        key_path,
        timing,
        function,
        additive: flags & 1 != 0,
        cumulative: flags & 2 != 0,
        removed_on_completion: flags & 4 != 0,
        kind,
    })
}

fn kind_is_group(k: &AnimKind) -> bool {
    matches!(k, AnimKind::Group { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn sample() -> Commit {
        let mut kf = Animation::keyframe(
            Prop::Transform,
            vec![
                Value::Transform(Transform3D::IDENTITY),
                Value::Transform(Transform3D::scale(2.0, 2.0, 1.0)),
            ],
        );
        kf.timing.repeat_count = f64::INFINITY;
        kf.function = Some(TimingFunction::EASE_IN);
        Commit {
            seq: 7,
            txid: 3,
            commit_time: 1.5,
            ops: vec![
                Op::Create {
                    id: LayerId(1),
                    kind: LayerKind::Shape,
                },
                Op::Set {
                    id: LayerId(1),
                    prop: Prop::Path,
                    value: Value::Path(Some(vec![
                        PathEl::Move(Point::new(0.0, 0.0)),
                        PathEl::Cubic(
                            Point::new(1.0, 2.0),
                            Point::new(3.0, 4.0),
                            Point::new(5.0, 6.0),
                        ),
                        PathEl::Close,
                    ])),
                },
                Op::Set {
                    id: LayerId(1),
                    prop: Prop::String,
                    value: crate::layer::text("héllo"),
                },
                Op::Insert {
                    parent: LayerId(2),
                    child: LayerId(1),
                    index: APPEND,
                },
                Op::AddAnimation {
                    id: LayerId(1),
                    key: String::from("k"),
                    anim: Animation::group(vec![kf]),
                },
                Op::DefineImage {
                    image: 4,
                    width: 1,
                    height: 2,
                    rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
                },
                Op::SetRoot { id: LayerId(2) },
            ],
        }
    }

    #[test]
    fn round_trip() {
        let c = sample();
        let b = encode(&c);
        assert_eq!(decode(&b), Ok(c));
    }

    #[test]
    fn every_truncation_is_rejected() {
        let b = encode(&sample());
        for n in 0..b.len() {
            assert!(decode(&b[..n]).is_err(), "prefix {n}");
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(decode(&t), Err(WireError::Trailing));
    }

    #[test]
    fn bad_headers_and_limits() {
        let mut b = encode(&sample());
        b[4] = 1;
        assert_eq!(decode(&b), Err(WireError::BadVersion(1)));
        b[0] = b'X';
        assert_eq!(decode(&b), Err(WireError::BadMagic));
        let mut h = Vec::new();
        h.extend_from_slice(MAGIC);
        h.push(0);
        h.extend_from_slice(&[0; 24]);
        h.extend_from_slice(&(MAX_OPS + 1).to_le_bytes());
        assert_eq!(decode(&h), Err(WireError::Overflow("ops")));
        // NaN is rejected.
        let mut c = sample();
        c.commit_time = f64::NAN;
        assert_eq!(decode(&encode(&c)), Err(WireError::BadFloat));
    }

    #[test]
    fn group_depth_limited() {
        let mut a = Animation::basic(Prop::Opacity, None, None);
        for _ in 0..=MAX_GROUP_DEPTH {
            a = Animation::group(vec![a]);
        }
        let c = Commit {
            seq: 1,
            txid: 1,
            commit_time: 0.0,
            ops: vec![Op::AddAnimation {
                id: LayerId(1),
                key: String::from("g"),
                anim: a,
            }],
        };
        assert_eq!(decode(&encode(&c)), Err(WireError::TooDeep));
    }
}
