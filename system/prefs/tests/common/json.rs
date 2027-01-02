//! Minimal JSON emitter for vectors (no serde). Values: {"bool":b} {"int":n}
//! {"real":x} {"date":x} {"data":"hex"} {"string":s} {"array":[..]} {"dict":{..}}.
use tirol_prefs::Value;

pub fn s(x: &str) -> String {
    let mut o = String::from("\"");
    for c in x.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("\\u{:04x}", u));
                }
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn real(x: f64) -> String {
    // Rust's shortest round-trip form; Python's float() reads it back exactly.
    let t = format!("{x:?}");
    t
}

pub fn value(v: &Value) -> String {
    match v {
        Value::Bool(b) => format!("{{\"bool\":{b}}}"),
        Value::Int(n) => format!("{{\"int\":{n}}}"),
        Value::Real(x) => format!("{{\"real\":{}}}", real(*x)),
        Value::Date(x) => format!("{{\"date\":{}}}", real(*x)),
        Value::Data(d) => format!("{{\"data\":\"{}\"}}", hex(d)),
        Value::String(t) => format!("{{\"string\":{}}}", s(t)),
        Value::Array(a) => format!(
            "{{\"array\":[{}]}}",
            a.iter().map(value).collect::<Vec<_>>().join(",")
        ),
        Value::Dict(d) => format!(
            "{{\"dict\":{{{}}}}}",
            d.iter()
                .map(|(k, v)| format!("{}:{}", s(k), value(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}
