//! Plan v=0 as JSON for host tests. Addresses are lower-case hex strings, names are
//! JSON strings (bytes outside printable ASCII escaped as \u00XX), addends are signed
//! decimal. Field order is fixed so output is byte-stable.

use crate::{
    Action, BindClass, DylibKind, ExportKind, ExportValue, FileType, FixupPlan, FixupSource,
    Ordinal,
};
use alloc::string::String;
use core::fmt::Write;

fn s(out: &mut String, b: &[u8]) {
    out.push('"');
    for &c in b {
        match c {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(c as char),
            _ => {
                let _ = write!(out, "\\u{:04x}", c);
            }
        }
    }
    out.push('"');
}

fn ordinal(o: Ordinal) -> String {
    match o {
        Ordinal::SelfImage => String::from("\"self\""),
        Ordinal::MainExecutable => String::from("\"main\""),
        Ordinal::FlatLookup => String::from("\"flat\""),
        Ordinal::WeakLookup => String::from("\"weak\""),
        Ordinal::Dylib(n) => alloc::format!("{n}"),
    }
}

/// Render a plan. One fixup, import or export per line.
pub fn to_json(p: &FixupPlan) -> String {
    let mut o = String::new();
    let ft = match p.filetype {
        FileType::Execute => "execute",
        FileType::Dylib => "dylib",
        FileType::Bundle => "bundle",
    };
    let _ = write!(
        o,
        "{{\"v\":{},\"filetype\":\"{ft}\",\"base\":\"{:#x}\",",
        p.v, p.base
    );
    match p.source {
        FixupSource::None => o.push_str("\"source\":\"none\",\"pointer_format\":null,\n"),
        FixupSource::Opcodes => o.push_str("\"source\":\"opcodes\",\"pointer_format\":null,\n"),
        FixupSource::Chained { pointer_format } => {
            let _ = write!(
                o,
                "\"source\":\"chained\",\"pointer_format\":{pointer_format},\n"
            );
        }
    }
    o.push_str("\"segments\":[");
    for (i, g) in p.segments.iter().enumerate() {
        o.push_str(if i == 0 { "\n" } else { ",\n" });
        o.push_str("{\"name\":");
        s(&mut o, &g.name);
        let _ = write!(
            o,
            ",\"vmaddr\":\"{:#x}\",\"vmsize\":\"{:#x}\",\"fileoff\":\"{:#x}\",\"filesize\":\"{:#x}\",\"maxprot\":{},\"initprot\":{}}}",
            g.vmaddr, g.vmsize, g.fileoff, g.filesize, g.maxprot, g.initprot
        );
    }
    o.push_str("],\n\"dylibs\":[");
    for (i, d) in p.dylibs.iter().enumerate() {
        o.push_str(if i == 0 { "\n" } else { ",\n" });
        o.push_str("{\"name\":");
        s(&mut o, &d.name);
        let k = match d.kind {
            DylibKind::Load => "load",
            DylibKind::Weak => "weak",
            DylibKind::Reexport => "reexport",
            DylibKind::Lazy => "lazy",
            DylibKind::Upward => "upward",
        };
        let _ = write!(o, ",\"kind\":\"{k}\"}}");
    }
    o.push_str("],\n\"imports\":[");
    for (i, m) in p.imports.iter().enumerate() {
        o.push_str(if i == 0 { "\n" } else { ",\n" });
        let _ = write!(o, "{{\"ordinal\":{},\"name\":", ordinal(m.ordinal));
        s(&mut o, &m.name);
        let _ = write!(o, ",\"weak_import\":{}}}", m.weak_import);
    }
    o.push_str("],\n\"fixups\":[");
    for (i, f) in p.fixups.iter().enumerate() {
        o.push_str(if i == 0 { "\n" } else { ",\n" });
        let _ = write!(
            o,
            "{{\"vmaddr\":\"{:#x}\",\"segment\":{},",
            f.vmaddr, f.segment
        );
        match f.action {
            Action::Rebase { target, high8 } => {
                let _ = write!(
                    o,
                    "\"kind\":\"rebase\",\"target\":\"{target:#x}\",\"high8\":{high8}}}"
                );
            }
            Action::Bind {
                import,
                addend,
                class,
            } => {
                let c = match class {
                    BindClass::Normal => "normal",
                    BindClass::Lazy => "lazy",
                    BindClass::Weak => "weak",
                };
                let _ = write!(
                    o,
                    "\"kind\":\"bind\",\"import\":{import},\"addend\":{addend},\"class\":\"{c}\"}}"
                );
            }
        }
    }
    o.push_str("],\n\"strong_overrides\":[");
    for (i, n) in p.strong_overrides.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        s(&mut o, n);
    }
    o.push_str("],\n\"exports\":[");
    for (i, e) in p.exports.iter().enumerate() {
        o.push_str(if i == 0 { "\n" } else { ",\n" });
        o.push_str("{\"name\":");
        s(&mut o, &e.name);
        let k = match e.kind {
            ExportKind::Regular => "regular",
            ExportKind::ThreadLocal => "thread_local",
            ExportKind::Absolute => "absolute",
        };
        let _ = write!(o, ",\"kind\":\"{k}\",\"weak\":{},", e.weak);
        match &e.value {
            ExportValue::Offset(v) => {
                let _ = write!(o, "\"offset\":\"{v:#x}\"}}");
            }
            ExportValue::Absolute(v) => {
                let _ = write!(o, "\"absolute\":\"{v:#x}\"}}");
            }
            ExportValue::Reexport { ordinal: ord, name } => {
                let _ = write!(o, "\"reexport\":{{\"ordinal\":{},\"name\":", ordinal(*ord));
                s(&mut o, name);
                o.push_str("}}");
            }
            ExportValue::StubAndResolver { stub, resolver } => {
                let _ = write!(o, "\"stub\":\"{stub:#x}\",\"resolver\":\"{resolver:#x}\"}}");
            }
        }
    }
    o.push_str("]}\n");
    o
}
