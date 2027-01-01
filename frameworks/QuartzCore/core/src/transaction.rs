//! The client half: the model layer tree and CATransaction.
//!
//! Property changes update the model immediately and are recorded as ops of the
//! current transaction. Outside `begin`/`commit` an implicit transaction collects
//! them until [`Context::flush`] (the end of a run-loop turn). When the outermost
//! transaction commits, its ops become one [`wire::Commit`] record in the outbox.
//!
//! Implicit animations follow the CALayer default actions: changing an animatable
//! property of a layer the render server already knows (committed earlier) adds a
//! CABasicAnimation keyed by the property name, from the model value before this
//! transaction to the new one, with the transaction's duration (default 0.25 s)
//! and timing function (default kCAMediaTimingFunctionDefault, a hypothesis to
//! check on a Mac), unless actions are disabled.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::anim::{AnimKind, Animation};
use crate::layer::{applies, well_typed, Layer, LayerId, LayerKind};
use crate::timing::TimingFunction;
use crate::unsupported::Unsupported;
use crate::value::{Prop, Value};
use crate::wire::{self, Commit, Op, APPEND};

pub const DEFAULT_TRANSACTION_DURATION: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaError {
    UnknownLayer(LayerId),
    /// The property does not exist on this layer class.
    WrongClass(Prop),
    /// The value has the wrong kind for the property.
    WrongType(Prop),
    /// Sub-key paths can be animated but not set.
    NotStored(Prop),
    /// Adding the layer would make it its own ancestor.
    Cycle,
    /// `commit` without a matching `begin`.
    Unbalanced,
    BadImage,
    Unsupported(Unsupported),
}

#[derive(Clone, Debug, Default)]
struct Frame {
    disable_actions: Option<bool>,
    duration: Option<f64>,
    function: Option<TimingFunction>,
}

pub struct Context {
    layers: BTreeMap<LayerId, Layer>,
    next_id: u32,
    next_image: u32,
    /// Explicit frames; the implicit transaction is the empty stack.
    stack: Vec<Frame>,
    implicit: Frame,
    pending: Vec<Op>,
    /// Model values before the current transaction, for implicit `fromValue`s.
    before: BTreeMap<(LayerId, Prop), Value>,
    /// Layers the render server has seen.
    known: BTreeSet<LayerId>,
    seq: u64,
    txid: u64,
    outbox: Vec<Vec<u8>>,
    #[cfg(feature = "double-commit")]
    replay: Option<Vec<Op>>,
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

impl Context {
    pub fn new() -> Context {
        Context {
            layers: BTreeMap::new(),
            next_id: 1,
            next_image: 1,
            stack: Vec::new(),
            implicit: Frame::default(),
            pending: Vec::new(),
            before: BTreeMap::new(),
            known: BTreeSet::new(),
            seq: 0,
            txid: 0,
            outbox: Vec::new(),
            #[cfg(feature = "double-commit")]
            replay: None,
        }
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.get(&id)
    }

    fn layer_checked(&self, id: LayerId) -> Result<&Layer, CaError> {
        self.layers.get(&id).ok_or(CaError::UnknownLayer(id))
    }

    /// `[CALayer layer]`, `[CAShapeLayer layer]`, ...
    pub fn create_layer(&mut self, kind: LayerKind) -> LayerId {
        let id = LayerId(self.next_id);
        self.next_id += 1;
        self.layers.insert(id, Layer::new(kind));
        self.pending.push(Op::Create { id, kind });
        id
    }

    /// Registers premultiplied RGBA8 pixels (rows top to bottom) as a contents image.
    pub fn define_image(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> Result<u32, CaError> {
        if width == 0 || height == 0 || width > wire::MAX_IMAGE_DIM || height > wire::MAX_IMAGE_DIM
        {
            return Err(CaError::BadImage);
        }
        if rgba.len() as u64 != width as u64 * height as u64 * 4 {
            return Err(CaError::BadImage);
        }
        let image = self.next_image;
        self.next_image += 1;
        self.pending.push(Op::DefineImage {
            image,
            width,
            height,
            rgba,
        });
        Ok(image)
    }

    pub fn set_root(&mut self, id: LayerId) -> Result<(), CaError> {
        self.layer_checked(id)?;
        self.pending.push(Op::SetRoot { id });
        Ok(())
    }

    fn frame_value<T: Copy>(&self, f: impl Fn(&Frame) -> Option<T>) -> Option<T> {
        self.stack
            .iter()
            .rev()
            .find_map(&f)
            .or_else(|| f(&self.implicit))
    }

    fn top(&mut self) -> &mut Frame {
        match self.stack.last_mut() {
            Some(f) => f,
            None => &mut self.implicit,
        }
    }

    pub fn set_disable_actions(&mut self, v: bool) {
        self.top().disable_actions = Some(v);
    }
    pub fn set_animation_duration(&mut self, d: f64) {
        self.top().duration = Some(d);
    }
    pub fn set_animation_timing_function(&mut self, f: TimingFunction) {
        self.top().function = Some(f);
    }
    pub fn disable_actions(&self) -> bool {
        self.frame_value(|f| f.disable_actions).unwrap_or(false)
    }
    pub fn animation_duration(&self) -> f64 {
        self.frame_value(|f| f.duration)
            .unwrap_or(DEFAULT_TRANSACTION_DURATION)
    }

    /// Sets a model property (`layer.opacity = 0.5`).
    pub fn set(&mut self, id: LayerId, prop: Prop, value: Value) -> Result<(), CaError> {
        let layer = self.layer_checked(id)?;
        if prop.base() != prop {
            return Err(CaError::NotStored(prop));
        }
        if !applies(layer.kind, prop) {
            return Err(CaError::WrongClass(prop));
        }
        if !well_typed(prop, &value) {
            return Err(CaError::WrongType(prop));
        }
        let old = layer.get(prop);
        if old == value {
            return Ok(());
        }
        let from = self
            .before
            .entry((id, prop))
            .or_insert_with(|| old.clone())
            .clone();
        // Hidden and contents switch without an implicit animation here (Mac behaviour
        // for contents is a cross-fade; not modelled).
        let animate = prop.implicitly_animated()
            && !matches!(prop, Prop::Hidden | Prop::Contents)
            && self.known.contains(&id)
            && !self.disable_actions()
            && from != value;
        self.layers
            .get_mut(&id)
            .expect("checked")
            .props
            .insert(prop, value.clone());
        self.pending.push(Op::Set {
            id,
            prop,
            value: value.clone(),
        });
        if animate {
            let mut a = Animation::basic(prop, Some(from), Some(value));
            a.timing.duration = self.animation_duration();
            a.function = Some(
                self.frame_value(|f| f.function)
                    .unwrap_or(TimingFunction::DEFAULT),
            );
            let key = String::from(prop.key_path());
            // A later change in the same transaction replaces the earlier action.
            self.pending.retain(
                |op| !matches!(op, Op::AddAnimation { id: i, key: k, .. } if *i == id && *k == key),
            );
            self.pending.push(Op::AddAnimation { id, key, anim: a });
        }
        Ok(())
    }

    fn is_ancestor(&self, a: LayerId, mut of: LayerId) -> bool {
        loop {
            if a == of {
                return true;
            }
            match self.layers.get(&of).and_then(|l| l.superlayer) {
                Some(p) => of = p,
                None => return false,
            }
        }
    }

    /// `[parent addSublayer:child]` (`index = None`) or `insertSublayer:atIndex:`.
    pub fn insert_sublayer(
        &mut self,
        parent: LayerId,
        child: LayerId,
        index: Option<usize>,
    ) -> Result<(), CaError> {
        self.layer_checked(parent)?;
        self.layer_checked(child)?;
        if self.is_ancestor(child, parent) {
            return Err(CaError::Cycle);
        }
        self.detach(child);
        let subs = &mut self.layers.get_mut(&parent).expect("checked").sublayers;
        let at = index.map(|i| i.min(subs.len())).unwrap_or(subs.len());
        subs.insert(at, child);
        self.layers.get_mut(&child).expect("checked").superlayer = Some(parent);
        self.pending.push(Op::Insert {
            parent,
            child,
            index: index.map(|i| i as u32).unwrap_or(APPEND),
        });
        Ok(())
    }

    pub fn add_sublayer(&mut self, parent: LayerId, child: LayerId) -> Result<(), CaError> {
        self.insert_sublayer(parent, child, None)
    }

    fn detach(&mut self, child: LayerId) {
        if let Some(p) = self.layers.get(&child).and_then(|l| l.superlayer) {
            if let Some(pl) = self.layers.get_mut(&p) {
                pl.sublayers.retain(|c| *c != child);
            }
            self.layers.get_mut(&child).expect("exists").superlayer = None;
        }
    }

    pub fn remove_from_superlayer(&mut self, child: LayerId) -> Result<(), CaError> {
        self.layer_checked(child)?;
        self.detach(child);
        self.pending.push(Op::Remove { child });
        Ok(())
    }

    /// `[layer addAnimation:anim forKey:key]`. A `beginTime` of 0 starts at commit time.
    pub fn add_animation(
        &mut self,
        id: LayerId,
        key: &str,
        anim: Animation,
    ) -> Result<(), CaError> {
        let layer = self.layer_checked(id)?;
        anim.check().map_err(CaError::Unsupported)?;
        check_targets(layer, &anim)?;
        if key.len() > wire::MAX_KEY as usize {
            return Err(CaError::WrongType(Prop::Bounds));
        }
        self.pending.push(Op::AddAnimation {
            id,
            key: String::from(key),
            anim,
        });
        Ok(())
    }

    pub fn remove_animation(&mut self, id: LayerId, key: &str) -> Result<(), CaError> {
        self.layer_checked(id)?;
        self.pending.push(Op::RemoveAnimation {
            id,
            key: String::from(key),
        });
        Ok(())
    }

    pub fn remove_all_animations(&mut self, id: LayerId) -> Result<(), CaError> {
        self.layer_checked(id)?;
        self.pending.push(Op::RemoveAllAnimations { id });
        Ok(())
    }

    /// `[CATransaction begin]`.
    pub fn begin(&mut self) {
        self.stack.push(Frame::default());
    }

    /// `[CATransaction commit]`. Returns the transaction id when this closed the
    /// outermost transaction (the server reports completion against it).
    pub fn commit(&mut self, now: f64) -> Result<Option<u64>, CaError> {
        if self.stack.pop().is_none() {
            return Err(CaError::Unbalanced);
        }
        if self.stack.is_empty() {
            Ok(Some(self.emit(now)))
        } else {
            Ok(None)
        }
    }

    /// End of a run-loop turn (`[CATransaction flush]`): commits the implicit
    /// transaction when no explicit one is open and something changed.
    pub fn flush(&mut self, now: f64) -> Option<u64> {
        #[cfg(feature = "double-commit")]
        if let Some(ops) = self.replay.take() {
            // Fault injection: the previous transaction is committed a second time.
            let saved = core::mem::replace(&mut self.pending, ops);
            let id = self.emit_inner(now);
            self.pending = saved;
            let _ = id;
        }
        if self.stack.is_empty() && !self.pending.is_empty() {
            Some(self.emit(now))
        } else {
            None
        }
    }

    fn emit(&mut self, now: f64) -> u64 {
        #[cfg(feature = "double-commit")]
        {
            self.replay = Some(self.pending.clone());
        }
        self.emit_inner(now)
    }

    fn emit_inner(&mut self, now: f64) -> u64 {
        self.seq += 1;
        self.txid += 1;
        let ops = core::mem::take(&mut self.pending);
        for op in &ops {
            if let Op::Create { id, .. } = op {
                self.known.insert(*id);
            }
        }
        let c = Commit {
            seq: self.seq,
            txid: self.txid,
            commit_time: now,
            ops,
        };
        self.outbox.push(wire::encode(&c));
        self.before.clear();
        self.implicit = Frame::default();
        self.txid
    }

    /// Encoded commits, oldest first, for the render server.
    pub fn take_outbox(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.outbox)
    }
}

fn check_targets(layer: &Layer, a: &Animation) -> Result<(), CaError> {
    if let AnimKind::Group { children } = &a.kind {
        return children.iter().try_for_each(|c| check_targets(layer, c));
    }
    let Some(k) = a.key_path else { return Ok(()) };
    if !applies(layer.kind, k.base()) {
        return Err(CaError::WrongClass(k));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;

    fn ops(ctx: &mut Context) -> Vec<Vec<Op>> {
        ctx.take_outbox()
            .iter()
            .map(|b| wire::decode(b).unwrap().ops)
            .collect()
    }

    #[test]
    fn implicit_transaction_and_actions() {
        let mut c = Context::new();
        let l = c.create_layer(LayerKind::Layer);
        c.set(l, Prop::Opacity, Value::Scalar(0.5)).unwrap();
        assert_eq!(c.flush(0.0), Some(1));
        let first = ops(&mut c);
        assert_eq!(first.len(), 1);
        // Not known before the first commit: no implicit animation.
        assert!(!first[0]
            .iter()
            .any(|o| matches!(o, Op::AddAnimation { .. })));
        c.set(l, Prop::Opacity, Value::Scalar(1.0)).unwrap();
        c.flush(1.0);
        let second = ops(&mut c);
        let anim = second[0]
            .iter()
            .find_map(|o| match o {
                Op::AddAnimation { key, anim, .. } => Some((key.clone(), anim.clone())),
                _ => None,
            })
            .unwrap();
        assert_eq!(anim.0, "opacity");
        assert_eq!(anim.1.timing.duration, 0.25);
        assert_eq!(
            anim.1.kind,
            AnimKind::Basic {
                from: Some(Value::Scalar(0.5)),
                to: Some(Value::Scalar(1.0)),
                by: None
            }
        );
        assert_eq!(c.flush(2.0), None);
    }

    #[test]
    fn nested_transactions_inherit_and_commit_once() {
        let mut c = Context::new();
        let l = c.create_layer(LayerKind::Layer);
        c.flush(0.0);
        c.take_outbox();
        c.begin();
        c.set_animation_duration(2.0);
        c.begin();
        assert_eq!(c.animation_duration(), 2.0);
        c.set_disable_actions(true);
        c.set(l, Prop::Position, Value::Point(Point::new(1.0, 1.0)))
            .unwrap();
        assert_eq!(c.commit(0.0), Ok(None));
        assert!(!c.disable_actions());
        c.set(l, Prop::Opacity, Value::Scalar(0.0)).unwrap();
        assert_eq!(c.commit(0.5), Ok(Some(2)));
        let o = ops(&mut c);
        assert_eq!(o.len(), 1);
        let anims: Vec<_> = o[0]
            .iter()
            .filter_map(|op| match op {
                Op::AddAnimation { key, anim, .. } => Some((key.as_str(), anim.timing.duration)),
                _ => None,
            })
            .collect();
        assert_eq!(anims, [("opacity", 2.0)]);
        assert_eq!(c.commit(1.0), Err(CaError::Unbalanced));
    }

    #[test]
    fn repeated_set_keeps_first_from() {
        let mut c = Context::new();
        let l = c.create_layer(LayerKind::Layer);
        c.flush(0.0);
        c.take_outbox();
        c.set(l, Prop::Opacity, Value::Scalar(0.5)).unwrap();
        c.set(l, Prop::Opacity, Value::Scalar(0.2)).unwrap();
        c.flush(1.0);
        let o = ops(&mut c);
        let anims: Vec<_> = o[0]
            .iter()
            .filter(|op| matches!(op, Op::AddAnimation { .. }))
            .collect();
        assert_eq!(anims.len(), 1);
        if let Op::AddAnimation { anim, .. } = anims[0] {
            assert_eq!(
                anim.kind,
                AnimKind::Basic {
                    from: Some(Value::Scalar(1.0)),
                    to: Some(Value::Scalar(0.2)),
                    by: None
                }
            );
        }
    }

    #[test]
    fn validation() {
        let mut c = Context::new();
        let a = c.create_layer(LayerKind::Layer);
        let b = c.create_layer(LayerKind::Shape);
        assert_eq!(
            c.set(a, Prop::StrokeEnd, Value::Scalar(0.5)),
            Err(CaError::WrongClass(Prop::StrokeEnd))
        );
        assert_eq!(
            c.set(b, Prop::Opacity, Value::Bool(true)),
            Err(CaError::WrongType(Prop::Opacity))
        );
        assert_eq!(
            c.set(b, Prop::TransformScale, Value::Scalar(1.0)),
            Err(CaError::NotStored(Prop::TransformScale))
        );
        c.add_sublayer(a, b).unwrap();
        assert_eq!(c.add_sublayer(b, a), Err(CaError::Cycle));
        assert_eq!(c.add_sublayer(a, a), Err(CaError::Cycle));
        assert_eq!(
            c.set(LayerId(99), Prop::Opacity, Value::Scalar(1.0)),
            Err(CaError::UnknownLayer(LayerId(99)))
        );
        let mut bad = Animation::basic(Prop::Opacity, None, None);
        bad.cumulative = true;
        assert_eq!(
            c.add_animation(a, "x", bad),
            Err(CaError::Unsupported(crate::unsupported::CUMULATIVE))
        );
        assert_eq!(
            c.add_animation(a, "y", Animation::basic(Prop::StrokeEnd, None, None)),
            Err(CaError::WrongClass(Prop::StrokeEnd))
        );
        assert_eq!(
            c.define_image(2, 2, alloc::vec![0; 15]),
            Err(CaError::BadImage)
        );
        // Moving a sublayer detaches it from its old parent.
        let p2 = c.create_layer(LayerKind::Layer);
        c.add_sublayer(p2, b).unwrap();
        assert!(c.layer(a).unwrap().sublayers.is_empty());
        assert_eq!(c.layer(b).unwrap().superlayer, Some(p2));
    }
}
