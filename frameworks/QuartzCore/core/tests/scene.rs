//! Drives `vectors/scene-v0.json` through the client Context and the render
//! server, with the CoreGraphics and compositor-surface stubs. With `M03_OUT` set
//! it writes `frames.json` and one PPM per named capture there, which `check.py`
//! converts and grades against the independent oracle.

mod stubs;
mod support;

use std::collections::BTreeMap;

use stubs::graphics::StubGraphics;
use stubs::surface::StubSurface;
use support::json::{parse, Json};
use tirol_quartzcore::anim::{AnimKind, Animation, CalcMode};
use tirol_quartzcore::layer::{default_value, PathEl};
use tirol_quartzcore::server::RenderServer;
use tirol_quartzcore::timing::{FillMode, TimingFunction};
use tirol_quartzcore::transaction::Context;
use tirol_quartzcore::value::consts;
use tirol_quartzcore::*;

fn color(j: &Json) -> Color {
    let v = j.nums();
    Color::rgba(v[0], v[1], v[2], v[3])
}

fn value(prop: Prop, j: &Json) -> Value {
    if prop != prop.base() {
        return Value::Scalar(j.num());
    }
    match (default_value(prop), j) {
        (Value::Scalar(_), _) => Value::Scalar(j.num()),
        (Value::Bool(_), Json::Bool(b)) => Value::Bool(*b),
        (Value::Point(_), _) => {
            let v = j.nums();
            Value::Point(Point::new(v[0], v[1]))
        }
        (Value::Rect(_), _) => {
            let v = j.nums();
            Value::Rect(Rect::new(v[0], v[1], v[2], v[3]))
        }
        (Value::OptColor(_), Json::Null) => Value::OptColor(None),
        (Value::OptColor(_), _) => Value::OptColor(Some(color(j))),
        (Value::Colors(_), _) => Value::Colors(j.arr().iter().map(color).collect()),
        (Value::Scalars(_), _) => Value::Scalars(j.nums()),
        (Value::Text(_), _) => layer::text(j.str()),
        (Value::Path(_), _) => Value::Path(Some(
            j.arr()
                .iter()
                .map(|e| {
                    let a = e.arr();
                    let p = |i: usize| Point::new(a[i].num(), a[i + 1].num());
                    match a[0].str() {
                        "M" => PathEl::Move(p(1)),
                        "L" => PathEl::Line(p(1)),
                        "Q" => PathEl::Quad(p(1), p(3)),
                        "C" => PathEl::Cubic(p(1), p(3), p(5)),
                        "Z" => PathEl::Close,
                        o => panic!("path element {o}"),
                    }
                })
                .collect(),
        )),
        (Value::Enum(_), _) => Value::Enum(match j.str() {
            "non-zero" => consts::FILL_NONZERO,
            "even-odd" => consts::FILL_EVEN_ODD,
            "axial" => consts::GRADIENT_AXIAL,
            "radial" => consts::GRADIENT_RADIAL,
            "conic" => consts::GRADIENT_CONIC,
            "natural" => consts::ALIGN_NATURAL,
            "left" => consts::ALIGN_LEFT,
            "right" => consts::ALIGN_RIGHT,
            "center" => consts::ALIGN_CENTER,
            "justified" => consts::ALIGN_JUSTIFIED,
            o => panic!("enum {o}"),
        }),
        (d, _) => panic!("cannot read {prop:?} ({d:?}) from {j:?}"),
    }
}

fn animation(j: &Json) -> Animation {
    let key = j
        .get("keyPath")
        .map(|k| Prop::from_key_path(k.str()).expect("key path"));
    let opt = |k: &str| j.get(k).map(|v| value(key.unwrap(), v));
    let mut a = match j.get("type").unwrap().str() {
        "basic" => {
            let mut a = Animation::basic(key.unwrap(), opt("from"), opt("to"));
            if let AnimKind::Basic { by, .. } = &mut a.kind {
                *by = opt("by");
            }
            a
        }
        "keyframe" => {
            let k = key.unwrap();
            let vals = j
                .get("values")
                .unwrap()
                .arr()
                .iter()
                .map(|v| value(k, v))
                .collect();
            let mut a = Animation::keyframe(k, vals);
            if let AnimKind::Keyframe {
                key_times, calc, ..
            } = &mut a.kind
            {
                if let Some(t) = j.get("keyTimes") {
                    *key_times = t.nums();
                }
                if let Some(c) = j.get("calcMode") {
                    *calc = match c.str() {
                        "linear" => CalcMode::Linear,
                        "discrete" => CalcMode::Discrete,
                        "paced" => CalcMode::Paced,
                        "cubic" => CalcMode::Cubic,
                        "cubicPaced" => CalcMode::CubicPaced,
                        o => panic!("calc mode {o}"),
                    };
                }
            }
            a
        }
        "group" => Animation::group(
            j.get("animations")
                .unwrap()
                .arr()
                .iter()
                .map(animation)
                .collect(),
        ),
        o => panic!("animation type {o}"),
    };
    let num = |k: &str| j.get(k).map(Json::num);
    if let Some(v) = num("duration") {
        a.timing.duration = v;
    }
    if let Some(v) = num("beginTime") {
        a.timing.begin_time = v;
    }
    if let Some(v) = num("speed") {
        a.timing.speed = v;
    }
    if let Some(v) = num("timeOffset") {
        a.timing.time_offset = v;
    }
    if let Some(v) = num("repeatCount") {
        a.timing.repeat_count = v;
    }
    if let Some(v) = num("repeatDuration") {
        a.timing.repeat_duration = v;
    }
    if let Some(Json::Bool(b)) = j.get("autoreverses") {
        a.timing.autoreverses = *b;
    }
    if let Some(Json::Bool(b)) = j.get("removedOnCompletion") {
        a.removed_on_completion = *b;
    }
    if let Some(Json::Bool(b)) = j.get("additive") {
        a.additive = *b;
    }
    if let Some(Json::Bool(b)) = j.get("cumulative") {
        a.cumulative = *b;
    }
    if let Some(f) = j.get("fillMode") {
        a.timing.fill_mode = match f.str() {
            "removed" => FillMode::Removed,
            "forwards" => FillMode::Forwards,
            "backwards" => FillMode::Backwards,
            "both" => FillMode::Both,
            o => panic!("fill mode {o}"),
        };
    }
    if let Some(f) = j.get("function") {
        a.function = Some(TimingFunction::named(f.str()).expect("timing function"));
    }
    a
}

fn kind(name: &str) -> LayerKind {
    match name {
        "CALayer" => LayerKind::Layer,
        "CAShapeLayer" => LayerKind::Shape,
        "CAGradientLayer" => LayerKind::Gradient,
        "CATextLayer" => LayerKind::Text,
        o => panic!("class {o}"),
    }
}

fn run_turn(ctx: &mut Context, names: &mut BTreeMap<String, LayerId>, ops: &[Json], now: f64) {
    for op in ops {
        let a = op.arr();
        let id = |i: usize| names[a[i].str()];
        match a[0].str() {
            "create" => {
                let l = ctx.create_layer(kind(a[2].str()));
                names.insert(a[1].str().to_string(), l);
            }
            "set" => {
                let p = Prop::from_key_path(a[2].str()).expect("property");
                ctx.set(id(1), p, value(p, &a[3])).expect("set");
            }
            "root" => ctx.set_root(id(1)).expect("root"),
            "add" => ctx.add_sublayer(id(1), id(2)).expect("add"),
            "remove" => ctx.remove_from_superlayer(id(1)).expect("remove"),
            "anim" => ctx
                .add_animation(id(1), a[2].str(), animation(&a[3]))
                .expect("anim"),
            "begin" => ctx.begin(),
            "commit" => {
                ctx.commit(now).expect("commit");
            }
            "disableActions" => ctx.set_disable_actions(a[1] == Json::Bool(true)),
            "duration" => ctx.set_animation_duration(a[1].num()),
            o => panic!("op {o}"),
        }
    }
}

#[test]
fn scene_v0() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let scene = parse(&std::fs::read_to_string(format!("{dir}/vectors/scene-v0.json")).unwrap());
    let (w, h) = (
        scene.get("width").unwrap().num() as u32,
        scene.get("height").unwrap().num() as u32,
    );
    let hz = scene.get("tick_hz").unwrap().num();
    let ticks = scene.get("ticks").unwrap().num() as u64;
    let turns = scene.get("turns").unwrap().arr();
    let captures: BTreeMap<u64, String> = scene
        .get("captures")
        .unwrap()
        .arr()
        .iter()
        .map(|c| {
            (
                c.get("tick").unwrap().num() as u64,
                c.get("name").unwrap().str().to_string(),
            )
        })
        .collect();
    let out = std::env::var("M03_OUT").ok();

    let mut ctx = Context::new();
    let mut names = BTreeMap::new();
    let mut server = RenderServer::new(w, h);
    let mut surface = StubSurface::new(w, h);
    let mut next_turn = 0;
    let mut presented = Vec::new();
    let mut errors = Vec::new();
    let mut completed = Vec::new();
    let mut unsupported = Vec::new();

    let deliver =
        |ctx: &mut Context, server: &mut RenderServer, errors: &mut Vec<String>, t: f64| {
            for bytes in ctx.take_outbox() {
                if let Err(e) = server.apply(&bytes) {
                    errors.push(format!("{t:.4}: {e:?}"));
                }
            }
        };

    // Client run-loop turns happen only on the scripted events, each ending in a
    // flush: animations run in the render server without waking the app.
    let events: Vec<(f64, usize)> = (0..turns.len())
        .map(|i| (turns[i].get("time").unwrap().num(), i))
        .collect();
    let mut next_event = 0;

    for k in 0..ticks {
        let now = k as f64 / hz;
        while next_event < events.len() && events[next_event].0 <= now {
            let (t, i) = events[next_event];
            run_turn(&mut ctx, &mut names, turns[i].get("ops").unwrap().arr(), t);
            next_turn += 1;
            ctx.flush(t);
            deliver(&mut ctx, &mut server, &mut errors, t);
            next_event += 1;
        }
        let r = server.tick(now, &mut surface, &StubGraphics);
        if r.presented {
            presented.push(k);
        }
        for tx in r.completed {
            completed.push(format!("[{k}, {tx}]"));
        }
        for u in r.unsupported {
            unsupported.push(format!("\"{}\"", u.0));
        }
        if let (Some(o), Some(name)) = (&out, captures.get(&k)) {
            std::fs::write(format!("{o}/{name}.ppm"), surface.ppm()).unwrap();
        }
    }
    assert_eq!(surface.presents.len() as u64, server.frames());
    assert_eq!(next_turn, turns.len(), "turns after the last tick");
    if let Some(o) = &out {
        let j = format!(
            "{{\"v\": 0, \"scene\": \"scene-v0\", \"feature_double_commit\": {}, \"ticks\": {ticks}, \"frames_presented\": {}, \"presented_ticks\": {:?}, \"apply_errors\": {:?}, \"completed\": [{}], \"unsupported\": [{}]}}\n",
            cfg!(feature = "double-commit"),
            server.frames(),
            presented,
            errors,
            completed.join(", "),
            unsupported.join(", ")
        );
        std::fs::write(format!("{o}/frames.json"), j).unwrap();
    }
    println!(
        "frames presented: {} of {ticks} ticks; apply errors: {errors:?}",
        server.frames()
    );
}
