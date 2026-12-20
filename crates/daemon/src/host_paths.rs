//! Host paths a sandbox may never mount (security R15): on canonical paths, so a symbolic link does not get
//! around them. Checked when a configuration is saved and before every start.

use std::path::{Path, PathBuf};

use cardea_core::model::Config;
use cardea_engine::files;

use crate::paths::Paths;

/// How a source may not meet a denied path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The source may not be it nor contain it; a folder inside it is fine (`/tmp/project`).
    Whole,
    /// Nor be inside it: everything under it is sensitive (`~/.ssh/keys`, `~/.config/autostart`).
    Under,
}

/// The denied paths, canonical, each with what it is.
fn denied(paths: &Paths, sandbox_folders: &[PathBuf]) -> Vec<(PathBuf, String, Reach)> {
    let home = &paths.home;
    let mut out: Vec<(PathBuf, String, Reach)> = Vec::new();
    let mut add =
        |p: PathBuf, what: &str, reach| out.push((files::canonical(&p), what.to_owned(), reach));
    if let Some(runtime) = paths.runtime.parent() {
        add(
            runtime.to_path_buf(),
            "your session's runtime folder (sockets of your desktop and Podman)",
            Reach::Under,
        );
    }
    for p in ["/run", "/var/run"] {
        add(p.into(), "the system's runtime folder", Reach::Under);
    }
    add("/dev".into(), "the device folder", Reach::Under);
    add("/proc".into(), "the process folder", Reach::Under);
    add("/sys".into(), "the kernel's folder", Reach::Under);
    add("/tmp".into(), "the shared temporary folder", Reach::Whole);
    add(home.clone(), "your home folder", Reach::Whole);
    add(
        home.join(".config"),
        "your settings folder (autostart, services)",
        Reach::Under,
    );
    add(
        home.join(".local"),
        "your local folder (programs, menu entries)",
        Reach::Under,
    );
    add(home.join(".ssh"), "your SSH keys", Reach::Under);
    add(home.join(".gnupg"), "your GnuPG keys", Reach::Under);
    add(paths.config.clone(), "Cardea's settings", Reach::Under);
    add(paths.data.clone(), "Cardea's data", Reach::Under);
    add(
        paths.sandboxes.clone(),
        "the folder of your sandboxes",
        Reach::Whole,
    );
    for f in sandbox_folders {
        if let Some(location) = f.parent() {
            add(
                location.to_path_buf(),
                "the folder of your sandboxes",
                Reach::Whole,
            );
        }
        add(f.clone(), "a sandbox folder", Reach::Under);
    }
    out
}

/// Why `source` (canonical) may not be mounted, if it may not: the closest denied path it meets ("is" first,
/// then "contains", then the deepest folder it is inside).
fn refused(source: &Path, list: &[(PathBuf, String, Reach)]) -> Option<String> {
    use files::Relation::{Contains, Inside, Same};
    list.iter()
        .filter_map(|(p, what, reach)| {
            let r = files::relation(source, p)?;
            let rank = match r {
                Same => 3,
                Contains => 2,
                Inside if *reach == Reach::Under => 1,
                Inside => return None,
            };
            Some((
                (rank, p.components().count()),
                format!("{} {what}", r.words()),
            ))
        })
        .max_by_key(|(key, _)| *key)
        .map(|(_, why)| why)
}

/// The first host path of `config` that may not be mounted, as (field, message). `sandbox_folders` are the
/// folders of every registered sandbox, this one included. The sandbox's own home (`<folder>/home`, or inside it)
/// stays allowed as its home.
pub fn problem(
    paths: &Paths,
    config: &Config,
    folder: &Path,
    sandbox_folders: &[PathBuf],
) -> Option<(&'static str, String)> {
    let mut all = sandbox_folders.to_vec();
    if !all.iter().any(|f| f == folder) {
        all.push(folder.to_path_buf());
    }
    let all: Vec<PathBuf> = all.iter().map(|f| files::canonical(f)).collect();
    let list = denied(paths, &all);
    if !config.home.disposable {
        let home = files::canonical(&match config.home.path.as_deref() {
            Some(p) => paths.expand(p),
            None => folder.join("home"),
        });
        let own = files::canonical(&folder.join("home"));
        if !home.starts_with(&own)
            && let Some(why) = refused(&home, &list)
        {
            return Some((
                "home.path",
                format!("the home {} {why}", paths.display(&home)),
            ));
        }
    }
    for f in &config.folders {
        let source = files::canonical(&paths.expand(&f.host));
        if let Some(why) = refused(&source, &list) {
            return Some((
                "folders",
                format!("the shared folder {} {why}", paths.display(&source)),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use cardea_core::model::{Folder, Mode, Trust};
    use std::os::unix::fs::symlink;

    fn paths(t: &Path) -> Paths {
        let home = t.join("me");
        Paths {
            config: home.join(".config/cardea"),
            data: home.join(".local/share/cardea"),
            runtime: t.join("run/user/1000/cardea"),
            sandboxes: home.join("Sandboxes"),
            home: home.clone(),
            podman: t.join("run/user/1000/podman/podman.sock"),
            applications: home.join(".local/share/applications"),
            icons: home.join(".cache/cardea/icons"),
            autostart: home.join(".config/autostart"),
        }
    }

    fn with_folder(host: &str) -> Config {
        let mut c = Config::defaults(Trust::Work);
        c.id = "box".into();
        c.folders.push(Folder {
            host: host.into(),
            mount: "/work/x".into(),
            mode: Mode::Rw,
        });
        c
    }

    #[test]
    fn hostile_sources_refused_project_folders_allowed() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        let me = p.home.clone();
        let folder = me.join("Sandboxes/box");
        std::fs::create_dir_all(me.join("projects/site")).unwrap();
        std::fs::create_dir_all(t.path().join("run/user/1000")).unwrap();
        symlink(t.path().join("run/user/1000"), me.join("runlink")).unwrap();
        let check = |host: &str| {
            problem(
                &p,
                &with_folder(host),
                &folder,
                std::slice::from_ref(&folder),
            )
        };
        for (host, words) in [
            ("~/", "is your home folder"),
            ("~/.ssh", "is your SSH keys"),
            ("~/.ssh/old", "is inside your SSH keys"),
            ("~/.config/cardea", "is Cardea's settings"),
            ("~/.config/autostart", "is inside your settings folder"),
            ("~/.local/bin", "is inside your local folder"),
            ("~/Sandboxes", "is the folder of your sandboxes"),
            ("~/Sandboxes/box/state", "is inside a sandbox folder"),
            ("~/runlink", "is your session's runtime folder"),
            (
                "~/runlink/podman",
                "is inside your session's runtime folder",
            ),
            ("/", "contains"),
            ("/tmp", "is the shared temporary folder"),
            ("/run/user", "is inside the system's runtime folder"),
            ("/dev/dri", "is inside the device folder"),
        ] {
            let (field, m) = check(host).unwrap_or_else(|| panic!("{host} allowed"));
            assert_eq!(field, "folders");
            assert!(m.contains(words), "{host}: {m}");
        }
        assert_eq!(check("~/projects/site"), None);
        assert_eq!(check("/tmp/build"), None);
    }

    #[test]
    fn homes() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        let folder = p.home.join("Sandboxes/box");
        let other = p.home.join("Sandboxes/other");
        let mut c = Config::defaults(Trust::Work);
        c.id = "box".into();
        // Its own home, inside the sandbox folder, is allowed.
        assert_eq!(
            problem(&p, &c, &folder, &[folder.clone(), other.clone()]),
            None
        );
        c.home.path = Some("~/Sandboxes/box/home/sub".into());
        assert_eq!(
            problem(&p, &c, &folder, std::slice::from_ref(&folder)),
            None
        );
        for (home, words) in [
            ("~/", "your home folder"),
            ("~/Sandboxes/box", "a sandbox folder"),
            ("~/Sandboxes/other/state", "inside a sandbox folder"),
            ("~/.local/share/cardea", "Cardea's data"),
        ] {
            c.home.path = Some(home.into());
            let (field, m) = problem(&p, &c, &folder, &[folder.clone(), other.clone()]).unwrap();
            assert_eq!(field, "home.path");
            assert!(m.contains(words), "{home}: {m}");
        }
        c.home.path = Some("~/homes/box".into());
        assert_eq!(problem(&p, &c, &folder, &[folder.clone(), other]), None);
        // A disposable home mounts nothing of the host.
        c.home.path = Some("~/".into());
        c.home.disposable = true;
        assert_eq!(
            problem(&p, &c, &folder, std::slice::from_ref(&folder)),
            None
        );
    }
}
