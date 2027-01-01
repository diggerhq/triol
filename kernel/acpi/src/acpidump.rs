//! Reader for the text format `acpidump` (ACPICA) prints and Linux users
//! capture: a `SIG @ 0x<phys>` line per table, then `<off>: <hex bytes>`
//! lines. Addresses are kept, so XSDT pointers resolve as on the machine.

extern crate std;
use crate::Phys;
use std::string::String;
use std::vec::Vec;

#[derive(Debug, Default)]
pub struct Dump {
    pub blobs: Vec<(String, u64, Vec<u8>)>,
}

impl Dump {
    pub fn parse(text: &str) -> Result<Dump, String> {
        let mut d = Dump::default();
        for (n, line) in text.lines().enumerate() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if let Some((sig, addr)) = t.split_once(" @ ") {
                let a = addr
                    .trim()
                    .trim_start_matches("0x")
                    .trim_start_matches("0X");
                let a =
                    u64::from_str_radix(a, 16).map_err(|e| std::format!("line {}: {e}", n + 1))?;
                d.blobs.push((sig.trim().into(), a, Vec::new()));
                continue;
            }
            let Some((off, rest)) = t.split_once(':') else {
                continue;
            };
            let Ok(off) = usize::from_str_radix(off.trim(), 16) else {
                continue;
            };
            let blob = d
                .blobs
                .last_mut()
                .ok_or_else(|| std::format!("line {}: data before a table header", n + 1))?;
            if off != blob.2.len() {
                return Err(std::format!("line {}: offset {off:#x} out of order", n + 1));
            }
            for tok in rest.split_whitespace().take(16) {
                if tok.len() != 2 {
                    break;
                }
                match u8::from_str_radix(tok, 16) {
                    Ok(b) => blob.2.push(b),
                    Err(_) => break,
                }
            }
        }
        Ok(d)
    }

    pub fn rsdp(&self) -> Option<u64> {
        self.blobs.iter().find(|b| b.0 == "RSDP").map(|b| b.1)
    }

    pub fn write(&self) -> String {
        let mut s = String::new();
        for (sig, addr, b) in &self.blobs {
            s += &std::format!("{sig} @ 0x{addr:016x}\n");
            for (i, c) in b.chunks(16).enumerate() {
                s += &std::format!("    {:04X}:", i * 16);
                for x in c {
                    s += &std::format!(" {x:02X}");
                }
                s.push('\n');
            }
            s.push('\n');
        }
        s
    }
}

impl Phys for Dump {
    fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        self.blobs.iter().find_map(|(_, a, b)| {
            let o = usize::try_from(addr.checked_sub(*a)?).ok()?;
            b.get(o..o.checked_add(len)?)
        })
    }
}
