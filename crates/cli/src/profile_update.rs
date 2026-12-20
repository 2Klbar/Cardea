//! `cardea profile-update <sandbox>`: what the sandbox's profile changed since it was applied, and applying it.

use cardea_core::profile_update::{Change, Kind};
use cardea_proto::{Method, ProfileDiff};
use serde_json::Value;

use crate::{call, connect};

pub fn run(id: String, dry_run: bool, all: bool, keys: Vec<String>) -> Result<(), String> {
    let (_, mut c) = connect()?;
    let diff: ProfileDiff = call(&mut c, Method::ProfileDiff { id: id.clone() })?;
    if diff.changes.is_empty() {
        out!("{id} is up to date with its profile {}.", diff.profile_name);
        return Ok(());
    }
    out!(
        "Changes of the profile {} ({}) for {id}:",
        diff.profile_name,
        diff.profile
    );
    if !diff.base_known {
        out!(
            "  (this sandbox predates profile updates: every difference is shown, none is ticked)"
        );
    }
    for ch in &diff.changes {
        out!("{}", line(ch));
    }
    if dry_run {
        return Ok(());
    }
    let chosen: Vec<String> = if keys.is_empty() {
        diff.changes
            .iter()
            .filter(|c| c.ticked)
            .map(|c| c.key.clone())
            .collect()
    } else {
        for k in &keys {
            if !diff.changes.iter().any(|c| &c.key == k) {
                return Err(format!("no change {k:?} (see the list above)"));
            }
        }
        keys
    };
    if chosen.is_empty() {
        out!("Nothing is ticked: name the changes to apply with --key <key>.");
        return Ok(());
    }
    if !all && !crate::confirm(&format!("Apply {} change(s)?", chosen.len()), false)? {
        return Ok(());
    }
    call::<Value>(
        &mut c,
        Method::ProfileApply {
            id: id.clone(),
            keys: chosen,
        },
    )?;
    out!(
        "{id} updated from its profile. A restart or a rebuild, when one is needed, shows in `cardea list`."
    );
    Ok(())
}

/// `[x] Added   packages/system/htop  (rebuild)  ! risk`
fn line(c: &Change) -> String {
    let kind = match c.kind {
        Kind::Added => "added",
        Kind::Removed => "removed",
        Kind::Changed => "changed",
        Kind::Conflict => "conflict",
    };
    let impact = format!("{:?}", c.impact).to_lowercase();
    let mut s = format!(
        "  [{}] {kind:<8} {}  ({impact})",
        if c.ticked { "x" } else { " " },
        c.key
    );
    if c.kind != Kind::Added {
        s += &format!("\n        now:     {}", short(&c.before));
    }
    if c.kind != Kind::Removed {
        s += &format!("\n        profile: {}", short(&c.after));
    }
    if let Some(r) = &c.risk {
        s += &format!("\n        ! widens: {r}");
    }
    s
}

fn short(v: &Value) -> String {
    let t = v.to_string();
    if t.chars().count() > 100 {
        format!("{}…", t.chars().take(100).collect::<String>())
    } else {
        t
    }
}
