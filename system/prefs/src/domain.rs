//! Preference domains and where they live.
//!
//! Facts (Apple's public CFPreferences reference and "Preferences Utilities"
//! documentation): a domain is (application, user, host); the application is a bundle
//! identifier or `kCFPreferencesAnyApplication`; user and host are "current" or "any".
//! Files: current user, any host is `~/Library/Preferences/<app>.plist`; current user,
//! current host is `~/Library/Preferences/ByHost/<app>.<host UUID>.plist`; any user is
//! under `/Library/Preferences`. The any-application domain is stored as
//! `.GlobalPreferences`. The search list `CFPreferencesCopyAppValue` walks is the order
//! of `Domain::search_list`. Any user, current host in `/Library/Preferences/ByHost` is
//! an assumption (the documentation only names the directory for the current user).
use alloc::string::String;
use alloc::vec::Vec;

/// `kCFPreferencesAnyApplication` (the string value of the CF constant).
pub const ANY_APPLICATION: &str = "kCFPreferencesAnyApplication";
/// `kCFPreferencesCurrentApplication`: resolved by the client to its bundle identifier.
pub const CURRENT_APPLICATION: &str = "kCFPreferencesCurrentApplication";
/// File stem of the any-application domain.
pub const GLOBAL_STEM: &str = ".GlobalPreferences";
/// Longest application name this daemon accepts (bytes). Bundle identifiers are far
/// shorter; the limit keeps a domain inside one protocol message.
pub const MAX_NAME: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum User {
    Current = 0,
    Any = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Host {
    Current = 0,
    Any = 1,
}

/// A preference domain. `app` is a bundle identifier or `ANY_APPLICATION`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Domain {
    pub app: String,
    pub user: User,
    pub host: Host,
}

/// Why a domain name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// `/`, NUL, a leading `.`, `..`, or the unresolved current-application constant.
    Invalid,
}

/// Validate an application name: it becomes a file name, so it must not escape the
/// preferences directory or collide with the global domain's file.
pub fn check_app(app: &str) -> Result<(), NameError> {
    if app.is_empty() {
        return Err(NameError::Empty);
    }
    if app.len() > MAX_NAME {
        return Err(NameError::TooLong);
    }
    if app == ANY_APPLICATION {
        return Ok(());
    }
    if app == CURRENT_APPLICATION
        || app.starts_with('.')
        || app.contains("..")
        || app.bytes().any(|c| c == b'/' || c == 0)
    {
        return Err(NameError::Invalid);
    }
    Ok(())
}

impl Domain {
    pub fn new(app: &str, user: User, host: Host) -> Result<Domain, NameError> {
        check_app(app)?;
        Ok(Domain {
            app: String::from(app),
            user,
            host,
        })
    }

    pub fn is_global(&self) -> bool {
        self.app == ANY_APPLICATION
    }

    /// The plist file: `home` is the user's home directory, `host_uuid` the
    /// current host's UUID string.
    pub fn path(&self, home: &str, host_uuid: &str) -> String {
        let mut p = String::new();
        match self.user {
            User::Current => {
                p.push_str(home.trim_end_matches('/'));
                p.push_str("/Library/Preferences/");
            }
            User::Any => p.push_str("/Library/Preferences/"),
        }
        if self.host == Host::Current {
            p.push_str("ByHost/");
        }
        p.push_str(if self.is_global() {
            GLOBAL_STEM
        } else {
            &self.app
        });
        if self.host == Host::Current {
            p.push('.');
            p.push_str(host_uuid);
        }
        p.push_str(".plist");
        p
    }

    /// The domains `CFPreferencesCopyAppValue(key, app)` consults, first match wins:
    /// app then global, current user before any user, current host before any host.
    /// Managed (forced) preferences, which would come first, are off.
    pub fn search_list(app: &str) -> Vec<Domain> {
        let mut out = Vec::with_capacity(8);
        for user in [User::Current, User::Any] {
            for a in [app, ANY_APPLICATION] {
                for host in [Host::Current, Host::Any] {
                    let d = Domain {
                        app: String::from(a),
                        user,
                        host,
                    };
                    if !out.contains(&d) {
                        out.push(d);
                    }
                }
            }
        }
        out
    }
}
