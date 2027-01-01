//! Adapter compiled when the Y02 client is available.
use super::{InfoDictionary, Preferences};
use tirol_mig::port::Mach;
use tirol_prefs::{client::Client, plist, proto::Status, Value};

pub struct Persistent<'a, M>(pub &'a mut Client, pub &'a mut M);
impl<M: Mach> Preferences for Persistent<'_, M> {
    type Value = Value;
    type Error = Status;
    fn copy(&mut self, app: &str, key: &str) -> Result<Option<Value>, Status> {
        self.0.copy_app_value(self.1, key, app)
    }
    fn set(&mut self, app: &str, key: &str, value: Option<&Value>) -> Result<(), Status> {
        self.0.set_app_value(self.1, key, value, app)
    }
    fn synchronize(&mut self, app: &str) -> Result<(), Status> {
        self.0.app_synchronize(self.1, app)
    }
}

pub struct Info(std::collections::BTreeMap<String, Value>);
impl Info {
    pub fn decode(b: &[u8]) -> std::io::Result<Self> {
        match plist::decode(b) {
            Ok(Value::Dict(d)) => Ok(Self(d)),
            _ => Err(std::io::ErrorKind::InvalidData.into()),
        }
    }
}
impl InfoDictionary for Info {
    fn string(&self, key: &str) -> Option<&str> {
        match self.0.get(key)? {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
}
