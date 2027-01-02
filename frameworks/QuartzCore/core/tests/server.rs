//! Render-server behaviour through the public client API, with the stubs.

mod stubs;

use stubs::graphics::StubGraphics;
use stubs::surface::StubSurface;
use tirol_quartzcore::anim::Animation;
use tirol_quartzcore::backend::NoGraphics;
use tirol_quartzcore::server::{RenderServer, ServerError};
use tirol_quartzcore::transaction::{CaError, Context};
use tirol_quartzcore::unsupported;
use tirol_quartzcore::*;

const W: u32 = 32;
const H: u32 = 24;

/// A root layer with one red child; everything committed at t = 0.
fn setup(kind: LayerKind) -> (Context, RenderServer, LayerId) {
    let mut ctx = Context::new();
    let root = ctx.create_layer(LayerKind::Layer);
    ctx.set(
        root,
        Prop::Bounds,
        Value::Rect(Rect::new(0.0, 0.0, W as f64, H as f64)),
    )
    .unwrap();
    ctx.set(
        root,
        Prop::Position,
        Value::Point(Point::new(W as f64 / 2.0, H as f64 / 2.0)),
    )
    .unwrap();
    ctx.set_root(root).unwrap();
    let c = ctx.create_layer(kind);
    ctx.set(c, Prop::Bounds, Value::Rect(Rect::new(0.0, 0.0, 8.0, 8.0)))
        .unwrap();
    ctx.set(c, Prop::Position, Value::Point(Point::new(8.0, 8.0)))
        .unwrap();
    ctx.set(
        c,
        Prop::BackgroundColor,
        Value::OptColor(Some(Color::rgba(1.0, 0.0, 0.0, 1.0))),
    )
    .unwrap();
    ctx.add_sublayer(root, c).unwrap();
    ctx.flush(0.0);
    let mut server = RenderServer::new(W, H);
    for b in ctx.take_outbox() {
        server.apply(&b).unwrap();
    }
    (ctx, server, c)
}

fn deliver(ctx: &mut Context, server: &mut RenderServer) {
    for b in ctx.take_outbox() {
        server.apply(&b).unwrap();
    }
}

#[test]
fn identical_record_delivered_twice_is_rejected() {
    let mut ctx = Context::new();
    let l = ctx.create_layer(LayerKind::Layer);
    ctx.set_root(l).unwrap();
    ctx.flush(0.0);
    let rec = ctx.take_outbox().remove(0);
    let mut server = RenderServer::new(W, H);
    assert!(server.apply(&rec).is_ok());
    assert_eq!(
        server.apply(&rec),
        Err(ServerError::Replay { seq: 1, last: 1 })
    );
}

#[test]
fn static_scene_presents_once() {
    let (_ctx, mut server, _) = setup(LayerKind::Layer);
    let mut s = StubSurface::new(W, H);
    for k in 0..10 {
        let t = server.tick(k as f64 / 60.0, &mut s, &StubGraphics);
        assert_eq!(t.presented, k == 0, "tick {k}");
    }
    assert_eq!(server.frames(), 1);
    // The child's centre pixel (8, 24 - 8) is red; the screen starts black.
    let o = ((H as usize - 8) * W as usize + 8) * 4;
    assert_eq!(&s.pixels[o..o + 4], &[0, 0, 255, 255]);
    assert_eq!(&s.pixels[0..4], &[0, 0, 0, 255]);
}

#[test]
fn implicit_action_animates_then_completes() {
    let (mut ctx, mut server, c) = setup(LayerKind::Layer);
    let mut s = StubSurface::new(W, H);
    server.tick(0.0, &mut s, &StubGraphics);
    ctx.set(c, Prop::Opacity, Value::Scalar(0.0)).unwrap();
    let tx = ctx.flush(0.01).unwrap();
    deliver(&mut ctx, &mut server);
    let mut frames = 0;
    let mut done = None;
    for k in 1..40 {
        let t = server.tick(k as f64 / 60.0, &mut s, &StubGraphics);
        frames += t.presented as u32;
        if t.completed.contains(&tx) {
            done = Some(k);
        }
    }
    // 0.25 s from t = 0.01: ticks 1..=15 animate, 16 shows the model value.
    assert_eq!(frames, 16);
    assert_eq!(done, Some(16));
}

#[test]
fn disabled_actions_change_in_one_frame() {
    let (mut ctx, mut server, c) = setup(LayerKind::Layer);
    let mut s = StubSurface::new(W, H);
    server.tick(0.0, &mut s, &StubGraphics);
    ctx.begin();
    ctx.set_disable_actions(true);
    ctx.set(c, Prop::Opacity, Value::Scalar(0.0)).unwrap();
    ctx.commit(0.01).unwrap();
    deliver(&mut ctx, &mut server);
    let presented: Vec<bool> = (1..5)
        .map(|k| {
            server
                .tick(k as f64 / 60.0, &mut s, &StubGraphics)
                .presented
        })
        .collect();
    assert_eq!(presented, [true, false, false, false]);
}

#[test]
fn damage_is_the_changed_layer_only() {
    let (mut ctx, mut server, c) = setup(LayerKind::Layer);
    let mut s = StubSurface::new(W, H);
    server.tick(0.0, &mut s, &StubGraphics);
    ctx.set_disable_actions(true);
    ctx.set(c, Prop::Position, Value::Point(Point::new(9.0, 8.0)))
        .unwrap();
    ctx.flush(0.01);
    deliver(&mut ctx, &mut server);
    let t = server.tick(1.0 / 60.0, &mut s, &StubGraphics);
    assert!(t.presented);
    // Old extent x 4..12 and new 5..13, y (flipped) 12..20.
    assert_eq!(
        (t.damage.x, t.damage.y, t.damage.w, t.damage.h),
        (4, 12, 9, 8)
    );
}

#[test]
fn unsupported_features_are_reported_by_name() {
    let (mut ctx, mut server, c) = setup(LayerKind::Layer);
    let mut s = StubSurface::new(W, H);
    ctx.set_disable_actions(true);
    ctx.set(c, Prop::ShadowOpacity, Value::Scalar(0.5)).unwrap();
    ctx.flush(0.0);
    deliver(&mut ctx, &mut server);
    let t = server.tick(0.0, &mut s, &StubGraphics);
    assert_eq!(t.unsupported, [unsupported::SHADOW]);
    // Reported once, not every frame.
    assert!(server
        .tick(1.0, &mut s, &StubGraphics)
        .unsupported
        .is_empty());

    let mut a = Animation::basic(Prop::Opacity, Some(Value::Scalar(0.0)), None);
    a.cumulative = true;
    assert_eq!(
        ctx.add_animation(c, "x", a),
        Err(CaError::Unsupported(unsupported::CUMULATIVE))
    );
}

#[test]
fn shapes_without_coregraphics_trap_as_unsupported() {
    let (mut ctx, mut server, c) = setup(LayerKind::Shape);
    let path = vec![
        layer::PathEl::Move(Point::new(0.0, 0.0)),
        layer::PathEl::Line(Point::new(8.0, 0.0)),
        layer::PathEl::Line(Point::new(0.0, 8.0)),
        layer::PathEl::Close,
    ];
    ctx.set_disable_actions(true);
    ctx.set(c, Prop::Path, Value::Path(Some(path))).unwrap();
    ctx.flush(0.0);
    deliver(&mut ctx, &mut server);
    let mut s = StubSurface::new(W, H);
    let t = server.tick(0.0, &mut s, &NoGraphics);
    assert_eq!(t.unsupported, [unsupported::PATH_RASTER]);
}

#[test]
fn wrong_class_is_refused_by_client() {
    let (mut ctx, _server, c) = setup(LayerKind::Layer);
    assert!(matches!(
        ctx.set(c, Prop::FillColor, Value::OptColor(None)),
        Err(CaError::WrongClass(_))
    ));
}
