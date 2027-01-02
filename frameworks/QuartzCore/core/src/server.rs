//! The render server: runs in the compositor process, applies commit records,
//! evaluates animations at frame times and composites damaged regions.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::anim::{Animation, PropAccess};
use crate::backend::{Graphics, IRect, Surface};
use crate::layer::{applies, well_typed, Layer, LayerId};
use crate::render::{self, Image, Placed, PresNode, PresTree, Renderer};
use crate::timing::MediaTiming;
use crate::unsupported::Unsupported;
use crate::value::{Prop, Value};
use crate::wire::{self, Op, WireError, APPEND};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerError {
    Wire(WireError),
    /// A commit whose sequence number is not newer than the last one applied.
    Replay {
        seq: u64,
        last: u64,
    },
    DuplicateLayer(LayerId),
    UnknownLayer(LayerId),
    UnknownImage(u32),
    WrongClass(LayerId, Prop),
    WrongType(LayerId, Prop),
    Cycle(LayerId),
    Unsupported(Unsupported),
}

#[derive(Clone, Debug)]
struct Attached {
    key: String,
    anim: Animation,
    txid: u64,
}

#[derive(Clone, Debug)]
struct Node {
    layer: Layer,
    anims: Vec<Attached>,
}

#[derive(Clone, Debug, Default)]
struct State {
    layers: BTreeMap<LayerId, Node>,
    root: Option<LayerId>,
    images: BTreeMap<u32, Image>,
    /// Outstanding animations per transaction.
    pending_tx: BTreeMap<u64, usize>,
    completed: Vec<u64>,
    images_changed: bool,
}

/// What one frame tick did.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    pub presented: bool,
    pub damage: IRect,
    /// Transactions whose animations have all finished (completion blocks).
    pub completed: Vec<u64>,
    /// Features met for the first time during this tick.
    pub unsupported: Vec<Unsupported>,
}

pub struct RenderServer {
    st: State,
    last_seq: u64,
    prev: Option<Vec<(Placed, Layer)>>,
    frames: u64,
    width: u32,
    height: u32,
    unsupported: Vec<Unsupported>,
}

struct Access<'a>(&'a mut Layer);

impl PropAccess for Access<'_> {
    fn get(&self, p: Prop) -> Value {
        self.0.get(p)
    }
    fn set(&mut self, p: Prop, v: Value) {
        self.0.props.insert(p, v);
    }
}

fn layer_timing(l: &Layer) -> MediaTiming {
    MediaTiming {
        begin_time: l.scalar(Prop::BeginTime),
        speed: l.scalar(Prop::Speed),
        time_offset: l.scalar(Prop::TimeOffset),
        ..MediaTiming::default()
    }
}

impl State {
    fn node(&mut self, id: LayerId) -> Result<&mut Node, ServerError> {
        self.layers
            .get_mut(&id)
            .ok_or(ServerError::UnknownLayer(id))
    }

    fn finish_anim(&mut self, txid: u64) {
        if let Some(n) = self.pending_tx.get_mut(&txid) {
            *n -= 1;
            if *n == 0 {
                self.pending_tx.remove(&txid);
                self.completed.push(txid);
            }
        }
    }

    fn detach(&mut self, child: LayerId) {
        if let Some(p) = self.layers.get(&child).and_then(|n| n.layer.superlayer) {
            if let Some(pn) = self.layers.get_mut(&p) {
                pn.layer.sublayers.retain(|c| *c != child);
            }
            if let Some(c) = self.layers.get_mut(&child) {
                c.layer.superlayer = None;
            }
        }
    }

    fn is_ancestor(&self, a: LayerId, mut of: LayerId) -> bool {
        loop {
            if a == of {
                return true;
            }
            match self.layers.get(&of).and_then(|n| n.layer.superlayer) {
                Some(p) => of = p,
                None => return false,
            }
        }
    }

    /// Time in `id`'s own timespace (after its speed, offset and begin time).
    fn layer_time(&self, id: LayerId, global: f64) -> f64 {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(c) = cur {
            chain.push(c);
            cur = self.layers.get(&c).and_then(|n| n.layer.superlayer);
        }
        let mut t = global;
        for c in chain.iter().rev() {
            if let Some(n) = self.layers.get(c) {
                t = layer_timing(&n.layer).local_time(t);
            }
        }
        t
    }

    fn apply(
        &mut self,
        op: Op,
        txid: u64,
        added: &mut Vec<(LayerId, usize)>,
    ) -> Result<(), ServerError> {
        match op {
            Op::Create { id, kind } => {
                if self.layers.contains_key(&id) {
                    return Err(ServerError::DuplicateLayer(id));
                }
                self.layers.insert(
                    id,
                    Node {
                        layer: Layer::new(kind),
                        anims: Vec::new(),
                    },
                );
            }
            Op::Set { id, prop, value } => {
                if let Value::Image(i) = value {
                    if i != 0 && !self.images.contains_key(&i) {
                        return Err(ServerError::UnknownImage(i));
                    }
                }
                let n = self.node(id)?;
                if !applies(n.layer.kind, prop) {
                    return Err(ServerError::WrongClass(id, prop));
                }
                if !well_typed(prop, &value) {
                    return Err(ServerError::WrongType(id, prop));
                }
                n.layer.props.insert(prop, value);
            }
            Op::Insert {
                parent,
                child,
                index,
            } => {
                self.node(parent)?;
                self.node(child)?;
                if self.is_ancestor(child, parent) {
                    return Err(ServerError::Cycle(child));
                }
                self.detach(child);
                let subs = &mut self.node(parent)?.layer.sublayers;
                let at = if index == APPEND {
                    subs.len()
                } else {
                    (index as usize).min(subs.len())
                };
                subs.insert(at, child);
                self.node(child)?.layer.superlayer = Some(parent);
            }
            Op::Remove { child } => {
                self.node(child)?;
                self.detach(child);
            }
            Op::Destroy { id } => {
                self.node(id)?;
                self.detach(id);
                let n = self.layers.remove(&id).expect("checked");
                for c in n.layer.sublayers {
                    if let Some(cn) = self.layers.get_mut(&c) {
                        cn.layer.superlayer = None;
                    }
                }
                for a in n.anims {
                    self.finish_anim(a.txid);
                }
                if self.root == Some(id) {
                    self.root = None;
                }
            }
            Op::AddAnimation { id, key, anim } => {
                anim.check().map_err(ServerError::Unsupported)?;
                let n = self.node(id)?;
                let mut replaced = None;
                if let Some(pos) = n.anims.iter().position(|a| a.key == key) {
                    replaced = Some(n.anims.remove(pos).txid);
                    added.retain(|(l, i)| *l != id || *i != pos);
                    for (l, i) in added.iter_mut() {
                        if *l == id && *i > pos {
                            *i -= 1;
                        }
                    }
                }
                n.anims.push(Attached { key, anim, txid });
                let idx = n.anims.len() - 1;
                added.push((id, idx));
                *self.pending_tx.entry(txid).or_insert(0) += 1;
                if let Some(t) = replaced {
                    self.finish_anim(t);
                }
            }
            Op::RemoveAnimation { id, key } => {
                let n = self.node(id)?;
                if let Some(pos) = n.anims.iter().position(|a| a.key == key) {
                    let t = n.anims.remove(pos).txid;
                    added.retain(|(l, i)| *l != id || *i != pos);
                    for (l, i) in added.iter_mut() {
                        if *l == id && *i > pos {
                            *i -= 1;
                        }
                    }
                    self.finish_anim(t);
                }
            }
            Op::RemoveAllAnimations { id } => {
                let n = self.node(id)?;
                let gone: Vec<u64> = n.anims.drain(..).map(|a| a.txid).collect();
                added.retain(|(l, _)| *l != id);
                for t in gone {
                    self.finish_anim(t);
                }
            }
            Op::DefineImage {
                image,
                width,
                height,
                rgba,
            } => {
                self.images.insert(
                    image,
                    Image {
                        width,
                        height,
                        rgba,
                    },
                );
                self.images_changed = true;
            }
            Op::SetRoot { id } => {
                self.node(id)?;
                self.root = Some(id);
            }
        }
        Ok(())
    }
}

impl RenderServer {
    pub fn new(width: u32, height: u32) -> RenderServer {
        RenderServer {
            st: State::default(),
            last_seq: 0,
            prev: None,
            frames: 0,
            width,
            height,
            unsupported: Vec::new(),
        }
    }

    /// Frames presented so far.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn unsupported(&self) -> &[Unsupported] {
        &self.unsupported
    }

    /// Applies one commit record atomically. Returns its transaction id.
    pub fn apply(&mut self, bytes: &[u8]) -> Result<u64, ServerError> {
        let c = wire::decode(bytes).map_err(ServerError::Wire)?;
        if c.seq <= self.last_seq {
            return Err(ServerError::Replay {
                seq: c.seq,
                last: self.last_seq,
            });
        }
        let mut st = self.st.clone();
        let mut added = Vec::new();
        for op in c.ops {
            st.apply(op, c.txid, &mut added)?;
        }
        // beginTime 0 means "at commit", in the layer's timespace.
        for (id, idx) in added {
            let t = st.layer_time(id, c.commit_time);
            if let Some(a) = st.layers.get_mut(&id).and_then(|n| n.anims.get_mut(idx)) {
                if a.anim.timing.begin_time == 0.0 {
                    a.anim.timing.begin_time = t;
                }
            }
        }
        if !st.pending_tx.contains_key(&c.txid) {
            st.completed.push(c.txid);
        }
        self.st = st;
        self.last_seq = c.seq;
        Ok(c.txid)
    }

    /// The presentation tree at global time `now`; drops finished animations.
    fn presentation(&mut self, now: f64) -> PresTree {
        let mut tree = PresTree::default();
        let Some(root) = self.st.root else {
            return tree;
        };
        let mut finished = Vec::new();
        fn build(
            st: &mut State,
            id: LayerId,
            parent_t: f64,
            tree: &mut PresTree,
            finished: &mut Vec<u64>,
        ) -> Option<usize> {
            let node = st.layers.get_mut(&id)?;
            let t = layer_timing(&node.layer).local_time(parent_t);
            node.anims.retain(|a| {
                if a.anim.finished(t) {
                    finished.push(a.txid);
                    false
                } else {
                    true
                }
            });
            let mut pres = node.layer.clone();
            for a in &node.anims {
                a.anim.apply(t, &mut Access(&mut pres));
            }
            let subs = node.layer.sublayers.clone();
            let idx = tree.nodes.len();
            tree.nodes.push(PresNode {
                id,
                layer: pres,
                children: Vec::new(),
            });
            for s in subs {
                if let Some(c) = build(st, s, t, tree, finished) {
                    tree.nodes[idx].children.push(c);
                }
            }
            Some(idx)
        }
        tree.root = build(&mut self.st, root, now, &mut tree, &mut finished);
        for t in finished {
            self.st.finish_anim(t);
        }
        tree
    }

    fn damage(&self, cur: &[(Placed, Layer)]) -> IRect {
        let screen = IRect::new(0, 0, self.width as i32, self.height as i32);
        let Some(prev) = &self.prev else {
            return screen;
        };
        if self.st.images_changed {
            return screen;
        }
        let mut d = IRect::default();
        let mut old: BTreeMap<LayerId, (usize, &(Placed, Layer))> = BTreeMap::new();
        for (i, p) in prev.iter().enumerate() {
            old.insert(p.0.id, (i, p));
        }
        for (i, c) in cur.iter().enumerate() {
            match old.remove(&c.0.id) {
                Some((j, p))
                    if j == i && p.0 == c.0 && p.1.props == c.1.props && p.1.kind == c.1.kind => {}
                Some((_, p)) => d = d.union(&p.0.extent).union(&c.0.extent),
                None => d = d.union(&c.0.extent),
            }
        }
        for (_, (_, p)) in old {
            d = d.union(&p.0.extent);
        }
        d.intersect(&screen)
    }

    /// One display-link tick at global time `now`: presents a frame when anything
    /// visible changed since the last presented frame.
    pub fn tick(&mut self, now: f64, surface: &mut dyn Surface, gfx: &dyn Graphics) -> Tick {
        let tree = self.presentation(now);
        let placed = render::layout(&tree, self.width, self.height);
        let cur: Vec<(Placed, Layer)> = placed
            .into_iter()
            .map(|p| {
                let l = tree
                    .nodes
                    .iter()
                    .find(|n| n.id == p.id)
                    .map(|n| n.layer.clone())
                    .expect("placed");
                (p, l)
            })
            .collect();
        let damage = self.damage(&cur);
        let mut newly = Vec::new();
        let mut notes = Vec::new();
        render::check(&tree, &mut notes);
        if !damage.is_empty() {
            let images = &self.st.images;
            let lookup = |id: u32| images.get(&id);
            let mut r = Renderer {
                tree: &tree,
                images: &lookup,
                gfx,
                height: self.height,
                region: damage,
                unsupported: Vec::new(),
            };
            let buf = r.render();
            notes.extend(r.unsupported);
            let stride = surface.stride();
            render::store(&buf, damage, surface.pixels_mut(), stride);
            surface.present(damage);
            self.frames += 1;
        }
        for u in notes {
            if !self.unsupported.contains(&u) {
                self.unsupported.push(u);
                newly.push(u);
            }
        }
        self.prev = Some(cur);
        self.st.images_changed = false;
        Tick {
            presented: !damage.is_empty(),
            damage,
            completed: core::mem::take(&mut self.st.completed),
            unsupported: newly,
        }
    }
}
