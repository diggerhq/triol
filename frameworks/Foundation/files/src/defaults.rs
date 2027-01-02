use std::collections::BTreeMap;

/// Persistent search (including host, user and global domains) belongs to Y02.
pub trait Preferences {
    type Value: Clone;
    type Error;
    fn copy(&mut self, app: &str, key: &str) -> Result<Option<Self::Value>, Self::Error>;
    fn set(&mut self, app: &str, key: &str, value: Option<&Self::Value>)
        -> Result<(), Self::Error>;
    fn synchronize(&mut self, app: &str) -> Result<(), Self::Error>;
}

pub struct Defaults<P: Preferences> {
    app: String,
    store: P,
    pub arguments: BTreeMap<String, P::Value>,
    pub registration: BTreeMap<String, P::Value>,
}

impl<P: Preferences> Defaults<P> {
    pub fn new(app: &str, store: P) -> Self {
        Self {
            app: app.into(),
            store,
            arguments: BTreeMap::new(),
            registration: BTreeMap::new(),
        }
    }
    pub fn get(&mut self, key: &str) -> Result<Option<P::Value>, P::Error> {
        if let Some(v) = self.arguments.get(key) {
            return Ok(Some(v.clone()));
        }
        Ok(self
            .store
            .copy(&self.app, key)?
            .or_else(|| self.registration.get(key).cloned()))
    }
    pub fn set(&mut self, key: &str, value: Option<&P::Value>) -> Result<(), P::Error> {
        self.store.set(&self.app, key, value)
    }
    pub fn synchronize(&mut self) -> Result<(), P::Error> {
        self.store.synchronize(&self.app)
    }
}
