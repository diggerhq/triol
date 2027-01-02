//! R03 stub: the CFPreferences entry points CoreFoundation will export, over this
//! crate's `Client`, with `Value` standing in for CFPropertyListRef. Names and
//! argument order follow Apple's public CFPreferences reference. Returns mimic CF:
//! copy returns `None` for a missing key, synchronize returns `false` on failure.
//! `CFPreferencesAppValueIsForced` is always false (managed preferences off).
use super::Port;
use tirol_prefs::client::Client;
use tirol_prefs::{Domain, Host, User, Value};

pub const ANY_APP: &str = tirol_prefs::domain::ANY_APPLICATION;

pub fn copy_app_value(c: &mut Client, p: &mut Port, key: &str, app: &str) -> Option<Value> {
    c.copy_app_value(p, key, app)
        .expect("CFPreferencesCopyAppValue")
}

pub fn set_app_value(c: &mut Client, p: &mut Port, key: &str, v: Option<Value>, app: &str) {
    // CFPreferencesSetAppValue returns void; a failure surfaces at synchronize.
    let _ = c.set_app_value(p, key, v.as_ref(), app);
}

pub fn app_synchronize(c: &mut Client, p: &mut Port, app: &str) -> bool {
    c.app_synchronize(p, app).is_ok()
}

pub fn copy_value(
    c: &mut Client,
    p: &mut Port,
    key: &str,
    app: &str,
    user: User,
    host: Host,
) -> Option<Value> {
    let d = Domain::new(app, user, host).ok()?;
    c.copy_value(p, key, &d).ok().flatten()
}

pub fn set_value(
    c: &mut Client,
    p: &mut Port,
    key: &str,
    v: Option<Value>,
    app: &str,
    user: User,
    host: Host,
) -> bool {
    let Ok(d) = Domain::new(app, user, host) else {
        return false;
    };
    c.set_value(p, key, v.as_ref(), &d).is_ok()
}

pub fn synchronize(c: &mut Client, p: &mut Port, app: &str, user: User, host: Host) -> bool {
    let Ok(d) = Domain::new(app, user, host) else {
        return false;
    };
    c.synchronize(p, &d).is_ok()
}

pub fn app_value_is_forced(_key: &str, _app: &str) -> bool {
    false
}
