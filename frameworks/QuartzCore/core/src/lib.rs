//! Tirol QuartzCore core (ticket M03).
//!
//! `no_std` + `alloc`, so the same code runs inside the compositor process in the
//! Tirol guest and in host tests. The client half ([`transaction::Context`]) owns the
//! model layer tree and the CATransaction stack; each commit becomes a versioned
//! (`v = 0`) byte record ([`wire`]). The render server ([`server::RenderServer`])
//! decodes commits, keeps the render tree and its animations, evaluates presentation
//! values at a frame time ([`timing`], [`anim`]) and CPU-composites the damaged part
//! of the screen ([`render`]) into a surface supplied by the compositor ([`backend`]).
//!
//! Path and text rasterization belong to CoreGraphics (Q01) and the surface to the
//! compositor (X01); both sit behind traits in [`backend`]. Anything not implemented
//! is reported through [`unsupported`] (`T0 UNSUPPORTED <launch> ca_<what>` in a guest).
#![cfg_attr(not(test), no_std)]
// Commit ops and animation kinds are short-lived values; boxing them buys nothing.
#![allow(clippy::large_enum_variant)]

extern crate alloc;

pub mod anim;
pub mod backend;
pub mod geom;
pub mod layer;
pub mod math;
pub mod render;
pub mod server;
pub mod timing;
pub mod transaction;
pub mod unsupported;
pub mod value;
pub mod wire;

pub use geom::{Point, Rect, Size, Transform3D};
pub use layer::{LayerId, LayerKind};
pub use value::{Color, Prop, Value};
