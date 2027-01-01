//! v=0 JSON rendering of a plan or error (host side; the kernel needs no JSON).
//! Addresses and values are lower-case hex strings.

use crate::plan::{Action, LinkPlan};
use crate::tlv::{PlannedTlv, TlvRange};
use crate::{ErrorKind, PlanError};
use alloc::format;
use alloc::string::String;
use core::fmt::Write;

fn s(out: &mut String, v: &str) {
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn h(v: u64) -> String {
    format!("\"{v:#x}\"")
}

pub fn plan_json(p: &LinkPlan) -> String {
    let mut o = String::from("{\"v\":0,\"status\":\"ok\",\"dylinker\":");
    match &p.dylinker {
        Some(d) => s(&mut o, d),
        None => o.push_str("null"),
    }
    let _ = write!(
        o,
        ",\"entry\":{{\"image\":0,\"pc\":{},\"stack_size\":{}}},\"images\":[",
        h(p.entry_pc),
        h(p.stack_size)
    );
    for (i, im) in p.images.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"index\":{i},\"path\":");
        s(&mut o, &im.path);
        let _ = write!(
            o,
            ",\"kind\":\"{}\",\"slide\":{},\"base\":{},\"deps\":[",
            im.kind,
            h(im.slide),
            h(im.base)
        );
        for (k, d) in im.deps.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            let _ = write!(
                o,
                "{{\"ordinal\":{},\"kind\":\"{}\",\"path\":",
                d.ordinal, d.kind
            );
            s(&mut o, &d.path);
            match d.image {
                Some(x) => {
                    let _ = write!(o, ",\"image\":{x}}}");
                }
                None => o.push_str(",\"image\":null}"),
            }
        }
        o.push_str("],\"segments\":[");
        for (k, g) in im.segments.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str("{\"name\":");
            s(&mut o, &g.name);
            let _ = write!(
                o,
                ",\"va\":{},\"vmsize\":{},\"fileoff\":{},\"filesize\":{},\"initprot\":{},\"maxprot\":{}}}",
                h(g.va),
                h(g.vmsize),
                h(g.fileoff),
                h(g.filesize),
                g.initprot,
                g.maxprot
            );
        }
        o.push_str("],\"ignored_commands\":[");
        for (k, c) in im.ignored.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&h(*c as u64));
        }
        o.push(']');
        if let Some(t) = &im.tlv {
            // Only images with TLV carry the key, so other plans are unchanged.
            tlv_json(&mut o, t);
        }
        o.push('}');
    }
    o.push_str("],\"init_order\":[");
    for (k, (i, pc)) in p.init_order.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"image\":{i},\"pc\":{}}}", h(*pc));
    }
    o.push_str("],\"fixups\":[");
    for (k, f) in p.fixups.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(o, "{{\"image\":{},\"addr\":{},", f.image, h(f.addr));
        match &f.action {
            Action::Rebase { value } => {
                let _ = write!(o, "\"kind\":\"rebase\",\"value\":{}}}", h(*value));
            }
            Action::Bind {
                symbol,
                ordinal,
                from,
                weak_import,
                resolved,
                lazy,
                flat,
                value,
            } => {
                o.push_str("\"kind\":\"bind\",\"symbol\":");
                s(&mut o, symbol);
                let from = match from {
                    Some(x) => format!("{x}"),
                    None => String::from("null"),
                };
                let _ = write!(
                    o,
                    ",\"ordinal\":{ordinal},\"from\":{from},\"weak_import\":{weak_import},\"resolved\":{resolved},\"lazy\":{lazy},\"value\":{}}}",
                    h(*value)
                );
                if *flat {
                    // Only flat binds carry the key, so two-level plans are unchanged.
                    o.insert_str(o.len() - 1, ",\"lookup\":\"flat\"");
                }
            }
        }
    }
    o.push_str("]}");
    o
}

fn ranges(o: &mut String, key: &str, rs: &[TlvRange]) {
    let _ = write!(o, ",\"{key}\":[");
    for (k, r) in rs.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"section\":");
        s(o, &r.section);
        let _ = write!(o, ",\"va\":{},\"size\":{}}}", h(r.va), h(r.size));
    }
    o.push(']');
}

/// `"tlv":{"count":n,"template":{..}|null,"vars":[..],"data":[..],"bss":[..],"descriptors":[..]}`
fn tlv_json(o: &mut String, t: &PlannedTlv) {
    let _ = write!(
        o,
        ",\"tlv\":{{\"count\":{},\"template\":",
        t.descriptors.len()
    );
    match &t.template {
        Some(m) => {
            let _ = write!(
                o,
                "{{\"va\":{},\"init_size\":{},\"total_size\":{},\"align_log2\":{}}}",
                h(m.va),
                h(m.init_size),
                h(m.total_size),
                m.align_log2
            );
        }
        None => o.push_str("null"),
    }
    ranges(o, "vars", &t.vars);
    ranges(o, "data", &t.data);
    ranges(o, "bss", &t.bss);
    o.push_str(",\"descriptors\":[");
    for (k, d) in t.descriptors.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"addr\":{},\"offset\":{},\"thunk\":{{\"symbol\":",
            h(d.addr),
            h(d.offset)
        );
        s(o, &d.thunk.symbol);
        let _ = write!(
            o,
            ",\"from\":{},\"value\":{}}}}}",
            d.thunk.from,
            h(d.thunk.value)
        );
    }
    o.push_str("]}");
}

pub fn error_json(e: &PlanError) -> String {
    let mut o = format!(
        "{{\"v\":0,\"status\":\"{}\",\"reason\":\"{}\",\"image\":",
        e.status(),
        e.reason()
    );
    s(&mut o, &e.image);
    o.push_str(",\"detail\":");
    s(&mut o, &e.detail);
    match &e.kind {
        ErrorKind::Malformed(m) => {
            let _ = write!(o, ",\"at\":{}", h(m.at));
        }
        ErrorKind::Unsupported(u) => {
            if let Some(v) = u.value() {
                let _ = write!(o, ",\"value\":{}", h(v));
            }
        }
        ErrorKind::FixupBounds {
            segment, offset, ..
        } => {
            let _ = write!(o, ",\"segment\":{segment},\"offset\":{}", h(*offset));
        }
        ErrorKind::Tlv { why } => {
            o.push_str(",\"why\":");
            s(&mut o, why);
        }
        ErrorKind::BadOrdinal(v) => {
            let _ = write!(o, ",\"ordinal\":{v}");
        }
        _ => {}
    }
    o.push('}');
    o
}
