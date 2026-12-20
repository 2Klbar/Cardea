//! The seccomp profile of a sandbox without nested namespaces (security R6): the host's Podman default profile,
//! plus denials of the kernel surfaces a quarantined app does not need.
//!
//! Denied: new user namespaces (`unshare` / `clone` with `CLONE_NEWUSER`), `clone3` (`ENOSYS`, so libc falls
//! back to `clone`, whose flags a filter can read), io_uring, `userfaultfd`, the kernel keyring, `bpf` and
//! `perf_event_open`. Errors are `EPERM` (`ENOSYS` for `clone3`), never a kill. Each named syscall is first taken
//! out of every rule of the default profile, so no other rule (an unconditional allow, a capability rule) can
//! let it through.

use serde_json::{Value, json};

/// `CLONE_NEWUSER`.
pub const CLONE_NEWUSER: u64 = 0x1000_0000;
const EPERM: u64 = 1;
const ENOSYS: u64 = 38;

/// Plainly denied with `EPERM`.
pub const DENIED: &[&str] = &[
    "io_uring_setup",
    "io_uring_enter",
    "io_uring_register",
    "userfaultfd",
    "keyctl",
    "add_key",
    "request_key",
    "bpf",
    "perf_event_open",
];

/// Architectures where `clone`'s flags are its second argument.
const CLONE_FLAGS_SECOND: &[&str] = &["SCMP_ARCH_S390", "SCMP_ARCH_S390X"];

/// Every syscall this module sets a rule for.
fn handled(name: &str) -> bool {
    DENIED.contains(&name) || matches!(name, "unshare" | "clone" | "clone3")
}

/// The hardened profile, from the text of the host's default profile.
pub fn harden(default_profile: &str) -> Result<String, String> {
    let mut p: Value = serde_json::from_str(default_profile)
        .map_err(|e| format!("the default seccomp profile is not valid JSON: {e}"))?;
    let Some(rules) = p.get_mut("syscalls").and_then(Value::as_array_mut) else {
        return Err("the default seccomp profile has no `syscalls` list".to_owned());
    };
    for rule in rules.iter_mut() {
        if let Some(names) = rule.get_mut("names").and_then(Value::as_array_mut) {
            names.retain(|n| !n.as_str().is_some_and(handled));
        }
        if rule
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(handled)
        {
            rule["names"] = json!([]);
            if let Some(o) = rule.as_object_mut() {
                o.remove("name");
            }
        }
    }
    rules.retain(|r| {
        r.get("names")
            .and_then(Value::as_array)
            .is_none_or(|n| !n.is_empty())
    });
    rules.extend(added());
    serde_json::to_string_pretty(&p).map_err(|e| e.to_string())
}

/// `flags & CLONE_NEWUSER == value`, on argument `index`.
fn newuser(index: u32, value: u64) -> Value {
    json!([{ "index": index, "value": CLONE_NEWUSER, "valueTwo": value, "op": "SCMP_CMP_MASKED_EQ" }])
}

fn added() -> Vec<Value> {
    let mut out = vec![
        json!({ "names": DENIED, "action": "SCMP_ACT_ERRNO", "errnoRet": EPERM }),
        json!({ "names": ["clone3"], "action": "SCMP_ACT_ERRNO", "errnoRet": ENOSYS }),
        json!({ "names": ["unshare"], "action": "SCMP_ACT_ALLOW", "args": newuser(0, 0) }),
        json!({ "names": ["unshare"], "action": "SCMP_ACT_ERRNO", "errnoRet": EPERM,
                "args": newuser(0, CLONE_NEWUSER) }),
    ];
    for (index, arches) in [(0, "excludes"), (1, "includes")] {
        let cond = json!({ "arches": CLONE_FLAGS_SECOND });
        out.push(
            json!({ "names": ["clone"], "action": "SCMP_ACT_ALLOW", "args": newuser(index, 0),
                         arches: cond }),
        );
        out.push(
            json!({ "names": ["clone"], "action": "SCMP_ACT_ERRNO", "errnoRet": EPERM,
                         "args": newuser(index, CLONE_NEWUSER), arches: cond }),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of Podman's default profile, cut down.
    const SAMPLE: &str = r#"{
      "defaultAction": "SCMP_ACT_ERRNO", "defaultErrnoRet": 38,
      "archMap": [ { "architecture": "SCMP_ARCH_X86_64", "subArchitectures": ["SCMP_ARCH_X86"] } ],
      "syscalls": [
        { "names": ["read", "write", "clone", "clone3", "unshare", "io_uring_setup"], "action": "SCMP_ACT_ALLOW" },
        { "names": ["bpf", "perf_event_open"], "action": "SCMP_ACT_ALLOW", "includes": { "caps": ["CAP_SYS_ADMIN"] } },
        { "names": ["keyctl"], "action": "SCMP_ACT_ERRNO", "errnoRet": 1 },
        { "names": ["personality"], "action": "SCMP_ACT_ALLOW",
          "args": [ { "index": 0, "value": 0, "op": "SCMP_CMP_EQ" } ] }
      ]
    }"#;

    fn rules(p: &Value, name: &str) -> Vec<Value> {
        p["syscalls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["names"].as_array().unwrap().iter().any(|n| n == name))
            .cloned()
            .collect()
    }

    #[test]
    fn adds_the_denials_and_keeps_the_rest() {
        let p: Value = serde_json::from_str(&harden(SAMPLE).unwrap()).unwrap();
        assert_eq!(p["defaultAction"], "SCMP_ACT_ERRNO");
        assert_eq!(p["archMap"][0]["architecture"], "SCMP_ARCH_X86_64");
        assert_eq!(rules(&p, "read")[0]["action"], "SCMP_ACT_ALLOW");
        assert_eq!(rules(&p, "personality")[0]["args"][0]["op"], "SCMP_CMP_EQ");
        // The capability rule is gone with its only names: nothing allows bpf any more.
        assert!(
            p["syscalls"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["includes"].get("caps").is_none())
        );
        for name in DENIED {
            let r = rules(&p, name);
            assert_eq!(r.len(), 1, "{name}: {r:?}");
            assert_eq!(r[0]["action"], "SCMP_ACT_ERRNO");
            assert_eq!(r[0]["errnoRet"], EPERM);
        }
        let c3 = rules(&p, "clone3");
        assert_eq!((c3.len(), &c3[0]["errnoRet"]), (1, &json!(ENOSYS)));
        let un = rules(&p, "unshare");
        assert_eq!(un.len(), 2);
        assert!(un.iter().all(|r| r["args"][0]["value"] == CLONE_NEWUSER));
        let allow = un.iter().find(|r| r["action"] == "SCMP_ACT_ALLOW").unwrap();
        assert_eq!(allow["args"][0]["valueTwo"], 0);
        let deny = un.iter().find(|r| r["action"] == "SCMP_ACT_ERRNO").unwrap();
        assert_eq!(deny["args"][0]["valueTwo"], CLONE_NEWUSER);
        let clone = rules(&p, "clone");
        assert_eq!(clone.len(), 4);
        assert!(
            clone
                .iter()
                .any(|r| r["args"][0]["index"] == 1
                    && r["includes"]["arches"][0] == "SCMP_ARCH_S390")
        );
        assert!(
            clone
                .iter()
                .any(|r| r["args"][0]["index"] == 0
                    && r["excludes"]["arches"][1] == "SCMP_ARCH_S390X")
        );
    }

    #[test]
    fn refuses_what_is_not_a_profile() {
        assert!(harden("{ not json").unwrap_err().contains("not valid JSON"));
        assert!(harden("{}").unwrap_err().contains("syscalls"));
    }
}
