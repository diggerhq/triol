//! STUB for F02's sysctl table (kernel/vmapi, PR #43, not merged when K10 was written).
//! Answers only the names K10's tests and guest probe read, with F02's types and the guest
//! values passed in. Replace with `tirol_vmapi::sysctl::by_name` once F02 merges.
use tirol_commpage::errno::ENOENT;
use tirol_commpage::sysctl::{Base, Value};
use tirol_commpage::{Fail, Ret};

pub struct F02Stub {
    pub ncpu: u32,
    pub memsize: u64,
    pub counter_hz: u64,
}

impl Base for F02Stub {
    fn by_name(&self, name: &str) -> Ret<Value> {
        match name {
            "hw.ncpu" | "hw.activecpu" | "hw.logicalcpu_max" => Ok(Value::Int(self.ncpu as i32)),
            "hw.pagesize" => Ok(Value::Quad(16384)),
            "hw.memsize" => Ok(Value::Quad(self.memsize)),
            "hw.tbfrequency" => Ok(Value::Quad(self.counter_hz)),
            "hw.machine" => Ok(Value::Str("arm64")),
            "kern.ostype" | "hw.model" | "hw.cpufamily" => Err(Fail::Unsupported {
                what: "f02_identity",
                errno: ENOENT,
            }),
            _ => Err(Fail::Unsupported {
                what: "sysctl_unknown",
                errno: ENOENT,
            }),
        }
    }
}
