//! Trust presets: choosing a trust level sets a group of settings, each of which stays editable.

use crate::model::{Blocked, Clipboard, Config, KeyringMode, Limits, Trust};

/// The settings a trust level sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub isolated_uid: bool,
    pub nested_namespaces: bool,
    pub disposable_home: bool,
    pub blocked: Blocked,
    pub keyring: KeyringMode,
    pub clipboard: Clipboard,
    pub limits: Limits,
}

impl Trust {
    pub fn preset(self) -> Preset {
        match self {
            Trust::Work => Preset {
                isolated_uid: false,
                nested_namespaces: true,
                disposable_home: false,
                blocked: Blocked::Reject,
                keyring: KeyringMode::Auto,
                clipboard: Clipboard::Shared,
                limits: Limits::default(),
            },
            Trust::Untrusted => Preset {
                isolated_uid: true,
                nested_namespaces: false,
                disposable_home: true,
                blocked: Blocked::Drop,
                keyring: KeyringMode::Off,
                clipboard: Clipboard::Off,
                // Decided values: a runaway or hostile program cannot take the whole computer.
                limits: Limits {
                    ram_gb: Some(4),
                    cpu_percent: Some(50),
                    pids: Some(1024),
                },
            },
        }
    }
}

impl Config {
    /// Sets the trust level and the settings of its preset. Settings outside the preset are kept.
    pub fn apply_trust(&mut self, trust: Trust) {
        let p = trust.preset();
        self.trust = trust;
        self.security.isolated_uid = p.isolated_uid;
        self.security.nested_namespaces = p.nested_namespaces;
        self.home.disposable = p.disposable_home;
        self.firewall.blocked = p.blocked;
        self.capabilities.keyring.mode = p.keyring;
        self.capabilities.clipboard = p.clipboard;
        self.security.set_limits(p.limits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::X11;

    #[test]
    fn untrusted_preset() {
        let c = Config::defaults(Trust::Untrusted);
        assert!(c.security.isolated_uid);
        assert!(!c.security.nested_namespaces);
        assert!(Config::defaults(Trust::Work).security.nested_namespaces);
        assert!(c.home.disposable);
        assert_eq!(c.firewall.blocked, Blocked::Drop);
        assert_eq!(c.capabilities.keyring.mode, KeyringMode::Off);
        assert_eq!(c.capabilities.clipboard, Clipboard::Off);
        assert_eq!(c.security.ram_limit_gb, Some(4));
        assert_eq!(c.security.cpu_limit_percent, Some(50));
        assert_eq!(c.security.pids_limit, Some(1024));
        assert_eq!(
            Config::defaults(Trust::Work).security.limits(),
            Limits::default()
        );
        // Risky settings are off in both presets.
        assert!(!c.capabilities.kvm && c.security.seccomp && c.firewall.enabled);
        assert_ne!(c.capabilities.x11, X11::Host);
    }

    #[test]
    fn switching_back_to_work_restores_the_work_preset_only() {
        let mut c = Config::defaults(Trust::Untrusted);
        c.capabilities.gpu = true;
        c.apply_trust(Trust::Work);
        assert_eq!(c, {
            let mut w = Config::defaults(Trust::Work);
            w.capabilities.gpu = true;
            w
        });
    }
}
