//! Updating a sandbox from its profile: a three-way comparison of the profile as last applied (the base), the
//! sandbox and the profile now. What the profile changed is proposed; what was set on the sandbox is kept; both
//! changed differently is a conflict. A change that weakens the sandbox is never proposed ticked.
//!
//! Only the parts a profile owns are compared; the sandbox's own (`id`, `name`, `profile`, `identity`, `home`,
//! `folders`, `protected_paths`, `autostart`) are never touched. Lists compare item by item (packages by source
//! and name, apps, services and sources by id, apt repositories by name), settings field by field.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::impact::{Impact, impact};
use crate::model::{Config, Trust};

/// Profile-owned fields compared as a whole.
const SCALARS: &[&str] = &["description", "icon", "base_image", "trust"];
/// Profile-owned objects compared field by field.
const OBJECTS: &[&str] = &[
    "capabilities",
    "security",
    "firewall",
    "setup",
    "links",
    "appearance",
];
/// Profile-owned lists compared item by item, with the fields that name an item.
const LISTS: &[(&str, &[&str])] = &[
    ("sources", &["id"]),
    ("apt_repos", &["name"]),
    ("packages", &["source", "name"]),
    ("apps", &["id"]),
    ("services", &["id"]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Added,
    Removed,
    Changed,
    /// Changed both in the profile and on the sandbox, differently.
    Conflict,
}

/// One proposed change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// `packages/<source>/<name>`, `apps/<id>`, `security.seccomp`, `base_image`…
    pub key: String,
    pub kind: Kind,
    /// On the sandbox now; `null` when absent.
    pub before: Value,
    /// In the profile; `null` when removed.
    pub after: Value,
    pub impact: Impact,
    /// What it loosens, when it weakens the sandbox.
    pub risk: Option<String>,
    /// Proposed by default.
    pub ticked: bool,
}

/// The profile-owned items of a config, by key.
fn items(c: &Config) -> BTreeMap<String, Value> {
    let v = whole(c);
    let mut out = BTreeMap::new();
    for k in SCALARS {
        out.insert((*k).to_owned(), v.get(*k).cloned().unwrap_or(Value::Null));
    }
    for k in OBJECTS {
        if let Some(Value::Object(o)) = v.get(*k) {
            for (f, value) in o {
                out.insert(format!("{k}.{f}"), value.clone());
            }
        }
    }
    for (k, names) in LISTS {
        if let Some(Value::Array(list)) = v.get(*k) {
            for item in list {
                out.insert(item_key(k, names, item), item.clone());
            }
        }
    }
    out
}

/// The config as JSON, with every profile-owned object present (a default one is left out when written).
fn whole(c: &Config) -> Map<String, Value> {
    let Value::Object(mut v) = serde_json::to_value(c).expect("configs serialize") else {
        unreachable!()
    };
    let objects = [
        ("capabilities", serde_json::to_value(&c.capabilities)),
        ("security", serde_json::to_value(&c.security)),
        ("firewall", serde_json::to_value(&c.firewall)),
        ("setup", serde_json::to_value(&c.setup)),
        ("links", serde_json::to_value(&c.links)),
        ("appearance", serde_json::to_value(&c.appearance)),
    ];
    for (k, o) in objects {
        v.insert(k.to_owned(), o.expect("configs serialize"));
    }
    v
}

fn item_key(list: &str, names: &[&str], item: &Value) -> String {
    let parts: Vec<&str> = names
        .iter()
        .map(|n| item.get(*n).and_then(Value::as_str).unwrap_or_default())
        .collect();
    format!("{list}/{}", parts.join("/"))
}

/// The changes the profile brings to the sandbox. `base`: the profile as last applied (`None` for a sandbox made
/// before 1.2: every difference is then shown, unticked).
pub fn diff(base: Option<&Config>, sandbox: &Config, profile: &Config) -> Vec<Change> {
    let (b, s, p) = (base.map(items), items(sandbox), items(profile));
    let keys: std::collections::BTreeSet<&String> = s.keys().chain(p.keys()).collect();
    let mut out = Vec::new();
    for key in keys {
        let (sv, pv) = (s.get(key), p.get(key));
        if sv == pv {
            continue;
        }
        let kind = match (&b, sv, pv) {
            (Some(b), sv, pv) => {
                let bv = b.get(key);
                if pv == bv {
                    // Set on the sandbox only: kept.
                    continue;
                }
                if sv != bv {
                    Kind::Conflict
                } else {
                    plain(sv, pv)
                }
            }
            (None, sv, pv) => plain(sv, pv),
        };
        let applied = apply(sandbox, profile, std::slice::from_ref(key));
        let risk = weakens(sandbox, &applied);
        let ticked = base.is_some() && kind != Kind::Conflict && risk.is_none();
        out.push(Change {
            key: key.clone(),
            kind,
            before: sv.cloned().unwrap_or(Value::Null),
            after: pv.cloned().unwrap_or(Value::Null),
            impact: impact(sandbox, &applied),
            risk,
            ticked,
        });
    }
    out
}

fn plain(sv: Option<&Value>, pv: Option<&Value>) -> Kind {
    match (sv, pv) {
        (None, Some(_)) => Kind::Added,
        (Some(_), None) => Kind::Removed,
        _ => Kind::Changed,
    }
}

/// What `after` opens that `before` did not: new risky-setting warnings, or new widening items of the profile
/// review (GPU, KVM, a looser firewall, a third-party repository, a custom source, the Work trust level…).
pub fn weakens(before: &Config, after: &Config) -> Option<String> {
    let old = crate::risk::warnings(before);
    // Work → Untrusted tightens the sandbox: what the Untrusted warnings compare with its preset is no loss.
    let hardened = before.trust == Trust::Work && after.trust == Trust::Untrusted;
    let mut new: Vec<String> = crate::risk::warnings(after)
        .into_iter()
        .filter(|w| !old.contains(w) && !(hardened && w.starts_with("untrusted sandbox")))
        .collect();
    let old_wide: Vec<_> = crate::profile::review(before)
        .into_iter()
        .filter(|i| i.wide)
        .collect();
    // Only what widens whatever the trust level, when the change is the move to Untrusted itself.
    let as_work = |c: &Config| {
        let mut w = c.clone();
        w.trust = Trust::Work;
        crate::profile::review(&w)
    };
    let work_wide = as_work(after);
    for i in crate::profile::review(after).into_iter().filter(|i| i.wide) {
        // Scripts are shown in the change itself; their own review is the profile import's.
        let from_trust = hardened && !work_wide.iter().any(|w| w.wide && w.title == i.title);
        if i.title != "Setup script" && !from_trust && !old_wide.contains(&i) {
            new.push(format!(
                "{}: {}",
                i.title,
                i.detail.lines().next().unwrap_or_default()
            ));
        }
    }
    if (!before.links.outgoing && after.links.outgoing)
        || after
            .links
            .allowed
            .iter()
            .any(|h| !before.links.allowed.contains(h))
    {
        new.push("links: more links may leave the sandbox".into());
    }
    (!new.is_empty()).then(|| new.join("; "))
}

/// `sandbox` with the profile's value for each of `keys` (an item absent from the profile is removed). Keys that
/// are not profile-owned are ignored.
pub fn apply(sandbox: &Config, profile: &Config, keys: &[String]) -> Config {
    let mut s = whole(sandbox);
    let p = whole(profile);
    for key in keys {
        if SCALARS.contains(&key.as_str()) {
            s.insert(key.clone(), p.get(key).cloned().unwrap_or(Value::Null));
        } else if let Some((object, field)) = key.split_once('.')
            && OBJECTS.contains(&object)
        {
            let from = p.get(object).and_then(|o| o.get(field)).cloned();
            if let Some(Value::Object(o)) = s.get_mut(object) {
                match from {
                    Some(v) => {
                        o.insert(field.to_owned(), v);
                    }
                    None => {
                        o.remove(field);
                    }
                }
            }
        } else if let Some((list, names)) = LISTS
            .iter()
            .find(|(l, _)| key.starts_with(&format!("{l}/")))
        {
            set_item(&mut s, &p, list, names, key);
        }
    }
    serde_json::from_value(Value::Object(s)).unwrap_or_else(|_| sandbox.clone())
}

fn set_item(
    s: &mut Map<String, Value>,
    p: &Map<String, Value>,
    list: &str,
    names: &[&str],
    key: &str,
) {
    let wanted = p
        .get(list)
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find(|i| item_key(list, names, i) == key))
        .cloned();
    let Some(Value::Array(items)) = s.get_mut(list) else {
        return;
    };
    let at = items.iter().position(|i| item_key(list, names, i) == key);
    match (at, wanted) {
        (Some(i), Some(v)) => items[i] = v,
        (Some(i), None) => {
            items.remove(i);
        }
        (None, Some(v)) => items.push(v),
        (None, None) => {}
    }
}

/// The changes ticked by default (`cardea profile-update --all`): never a conflict or a weakening change.
pub fn ticked(changes: &[Change]) -> Vec<String> {
    changes
        .iter()
        .filter(|c| c.ticked)
        .map(|c| c.key.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{App, Package, Toolkit};

    fn base() -> Config {
        let mut c = crate::builtin::profile("empty").unwrap();
        c.id = "p".into();
        c.name = "P".into();
        c.apps.push(App {
            id: "old".into(),
            name: "Old".into(),
            exec: vec!["old".into()],
            toolkit: Toolkit::Other,
            wants: Vec::new(),
            env: Default::default(),
            pinned: false,
            desktop_entry: false,
            icon: None,
            wm_class: None,
            schemes: Vec::new(),
        });
        c
    }

    fn sandbox(profile: &Config) -> Config {
        let mut s = profile.clone();
        s.id = "box".into();
        s.name = "My box".into();
        s.profile = Some("p".into());
        s
    }

    fn package(name: &str) -> Package {
        Package {
            source: "system".into(),
            name: name.into(),
            version: None,
            when: None,
        }
    }

    #[test]
    fn three_way() {
        let b = base();
        let mut s = sandbox(&b);
        let mut p = b.clone();
        // Profile only: proposed, ticked.
        p.packages.push(package("htop"));
        // Sandbox only: kept, not shown.
        s.capabilities.kvm = true;
        // Both, differently: a conflict, unticked.
        p.description = Some("from the profile".into());
        s.description = Some("mine".into());
        // Removed in the profile, untouched on the sandbox: proposed removal, ticked.
        p.apps.clear();
        // Sandbox-side fields are never compared.
        s.home.disposable = true;
        s.folders.push(crate::model::Folder {
            host: "/p".into(),
            mount: "/work/p".into(),
            mode: crate::model::Mode::Rw,
        });
        let d = diff(Some(&b), &s, &p);
        let by = |k: &str| {
            d.iter()
                .find(|c| c.key == k)
                .unwrap_or_else(|| panic!("{k}: {d:?}"))
        };
        assert_eq!(by("packages/system/htop").kind, Kind::Added);
        assert!(by("packages/system/htop").ticked);
        assert_eq!(by("packages/system/htop").impact, Impact::Rebuild);
        assert_eq!(by("description").kind, Kind::Conflict);
        assert!(!by("description").ticked);
        assert_eq!(by("apps/old").kind, Kind::Removed);
        assert!(by("apps/old").ticked);
        assert_eq!(d.len(), 3, "{d:?}");
        // Applying what is ticked leaves only the conflict.
        let applied = apply(&s, &p, &ticked(&d));
        assert!(applied.capabilities.kvm && applied.home.disposable && applied.folders.len() == 1);
        assert_eq!(applied.name, "My box");
        let again = diff(Some(&b), &applied, &p);
        assert_eq!(
            again.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["description"]
        );
        // Once the profile is the new base, nothing is left but what the sandbox set itself.
        assert!(diff(Some(&p), &applied, &p).is_empty());
    }

    #[test]
    fn weakening_changes_are_never_ticked() {
        let b = base();
        let s = sandbox(&b);
        let mut p = b.clone();
        p.security.seccomp = false;
        p.capabilities.gpu = true;
        p.trust = Trust::Untrusted;
        let d = diff(Some(&b), &s, &p);
        let by = |k: &str| d.iter().find(|c| c.key == k).unwrap();
        assert!(!by("security.seccomp").ticked);
        assert!(
            by("security.seccomp")
                .risk
                .as_deref()
                .unwrap()
                .contains("seccomp")
        );
        assert!(!by("capabilities.gpu").ticked);
        // Moving to Untrusted is not a weakening.
        assert!(
            by("trust").risk.is_none() && by("trust").ticked,
            "{:?}",
            by("trust")
        );
        // An outgoing-links change widens.
        let mut p = b.clone();
        p.links.outgoing = true;
        let d = diff(Some(&b), &s, &p);
        assert!(d.iter().all(|c| !c.ticked && c.risk.is_some()), "{d:?}");
    }

    #[test]
    fn without_a_base_every_difference_is_unticked() {
        let b = base();
        let mut s = sandbox(&b);
        s.capabilities.kvm = true;
        let mut p = b.clone();
        p.packages.push(package("htop"));
        let d = diff(None, &s, &p);
        assert_eq!(d.len(), 2);
        assert!(d.iter().all(|c| !c.ticked));
    }
}
