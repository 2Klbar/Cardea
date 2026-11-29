//! Cardea's own files on disk: private, never through a planted link, never half written (R3, R4).
//!
//! - [`write_file`]: a random temporary name in the same folder, opened exclusively without following links,
//!   its mode set at creation, then `fsync`, `rename` and `fsync` of the folder.
//! - [`create_dir`]: missing folders created with a given mode.
//! - [`tighten_dir`]: an existing folder of yours set to `0700`; one owned by someone else is refused.
//! - [`check_location`]: a folder that will hold sandboxes, refused when another user could change it.
//! - [`canonical`], [`relation`]: what a path really names, links resolved, and how two such paths meet.

use std::fs::{self, File, OpenOptions, Permissions};
use std::hash::BuildHasher;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Configuration files, rules and logs: yours alone.
pub const PRIVATE_FILE: u32 = 0o600;
/// Cardea's folders and every sandbox folder.
pub const PRIVATE_DIR: u32 = 0o700;
/// Files other programs of your session read as they are (menu entries).
pub const PUBLIC_FILE: u32 = 0o644;

fn nofollow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits() as i32
}

/// Creates `dir` and its missing parents; each folder made here gets `mode`. Existing ones are left as they are.
pub fn create_dir(dir: &Path, mode: u32) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(mode).create(dir)
}

/// A name no other write uses: the counter separates the writes of this process, the hash the processes.
fn temp_name(name: &std::ffi::OsStr) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let r = std::hash::RandomState::new().hash_one((n, nanos, std::process::id()));
    format!(".{}.{r:016x}.tmp", name.to_string_lossy())
}

/// Writes `bytes` to `path` with `mode`, whole or not at all. The folder must exist. Two writes of one file at
/// once each leave a whole file (the last one wins); a link at `path` is replaced, never followed.
pub fn write_file(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let (tmp, mut file) = (0..16)
        .find_map(|_| {
            let tmp = dir.join(temp_name(name));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .custom_flags(nofollow())
                .open(&tmp)
            {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                r => Some(r.map(|f| (tmp, f))),
            }
        })
        .unwrap_or_else(|| {
            Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "no free temporary name",
            ))
        })?;
    let written = file
        .write_all(bytes)
        // The umask may have taken bits off `mode`: set it exactly, on the open file.
        .and_then(|()| file.set_permissions(Permissions::from_mode(mode)))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    File::open(dir)?.sync_all()
}

/// Opens a log for appending, created with `mode`; a link at `path` is refused.
pub fn open_append(path: &Path, mode: u32) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(mode)
        .custom_flags(nofollow())
        .open(path)
}

fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// Sets an existing folder of yours to `0700`. A link, a file or a folder owned by someone else is refused.
pub fn tighten_dir(dir: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    if meta.uid() != uid() {
        return Err(format!(
            "{} belongs to another user (uid {}): Cardea uses only folders of yours",
            dir.display(),
            meta.uid()
        ));
    }
    if meta.mode() & 0o7777 != PRIVATE_DIR {
        fs::set_permissions(dir, Permissions::from_mode(PRIVATE_DIR))
            .map_err(|e| format!("cannot make {} private: {e}", dir.display()))?;
    }
    Ok(())
}

/// `location` (a folder for sandboxes, made later if missing) is safe when no other user can rename or replace
/// it or anything on its way: from it, or the deepest part that exists, up to `/`, every folder is yours or
/// root's, and writable by others only with the sticky bit (like `/tmp`). Group-writable is allowed for your own
/// primary group.
pub fn check_location(location: &Path) -> Result<(), String> {
    let mut existing = location.to_path_buf();
    while fs::symlink_metadata(&existing).is_err() {
        if !existing.pop() {
            break;
        }
    }
    let real = existing
        .canonicalize()
        .map_err(|e| format!("{}: {e}", existing.display()))?;
    let (me, group) = (uid(), rustix::process::getgid().as_raw());
    let mut dir: Option<PathBuf> = Some(real);
    while let Some(d) = dir {
        let meta = fs::metadata(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        let mode = meta.mode();
        let sticky = mode & 0o1000 != 0;
        let shared = mode & 0o002 != 0 || (mode & 0o020 != 0 && meta.gid() != group);
        if meta.uid() != me && meta.uid() != 0 {
            return Err(format!(
                "{} belongs to another user (uid {}): choose a folder of yours for sandboxes",
                d.display(),
                meta.uid()
            ));
        }
        if shared && !sticky {
            return Err(format!(
                "{} can be changed by other users: choose a folder only you can write to",
                d.display()
            ));
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    Ok(())
}

/// The real path `path` names, missing or not: its deepest existing part with links resolved, then the rest as
/// written. Lexical `.` and `..` are refused earlier, by validation.
pub fn canonical(path: &Path) -> PathBuf {
    canonical_at(path, 0)
}

/// `depth` counts the links followed by hand, against loops (40, like the kernel).
fn canonical_at(path: &Path, depth: u32) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    loop {
        if let Ok(mut real) = existing.canonicalize() {
            real.extend(rest.iter().rev());
            return real;
        }
        // A link to a folder not made yet (a home before its first start) names that folder.
        if depth < 40
            && let Ok(target) = fs::read_link(&existing)
        {
            let target = existing
                .parent()
                .map_or(target.clone(), |p| p.join(&target));
            let mut real = canonical_at(&target, depth + 1);
            real.extend(rest.iter().rev());
            return real;
        }
        match (
            existing.file_name().map(ToOwned::to_owned),
            existing.parent(),
        ) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// How two canonical paths meet, compared by whole components (`/srv/h` does not contain `/srv/home`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Same,
    /// The first is inside the second.
    Inside,
    /// The first contains the second.
    Contains,
}

pub fn relation(a: &Path, b: &Path) -> Option<Relation> {
    if a == b {
        Some(Relation::Same)
    } else if a.starts_with(b) {
        Some(Relation::Inside)
    } else if b.starts_with(a) {
        Some(Relation::Contains)
    } else {
        None
    }
}

impl Relation {
    pub fn words(self) -> &'static str {
        match self {
            Relation::Same => "is",
            Relation::Inside => "is inside",
            Relation::Contains => "contains",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn mode(p: &Path) -> u32 {
        fs::symlink_metadata(p).unwrap().mode() & 0o7777
    }

    #[test]
    fn written_with_the_mode_asked_whatever_the_umask() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("sandbox.json");
        write_file(&f, b"{}", PRIVATE_FILE).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"{}");
        assert_eq!(mode(&f), 0o600);
        write_file(&f, b"[]", PUBLIC_FILE).unwrap();
        assert_eq!(mode(&f), 0o644);
        // Nothing left behind.
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_planted_link_is_never_followed() {
        let t = tempfile::tempdir().unwrap();
        let victim = t.path().join("victim");
        fs::write(&victim, "precious").unwrap();
        // The old fixed temporary name, and the file itself, as links to the victim.
        symlink(&victim, t.path().join("registry.tmp")).unwrap();
        let f = t.path().join("registry.json");
        symlink(&victim, &f).unwrap();
        write_file(&f, b"new", PRIVATE_FILE).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "precious");
        assert!(!fs::symlink_metadata(&f).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&f).unwrap(), "new");
        // A log through a link is refused.
        assert!(open_append(&t.path().join("registry.tmp"), PRIVATE_FILE).is_err());
    }

    #[test]
    fn parallel_writes_each_leave_a_whole_file() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("settings.json");
        let texts: Vec<String> = (0..8).map(|i| format!("{i}").repeat(10_000)).collect();
        std::thread::scope(|s| {
            for text in &texts {
                let f = &f;
                s.spawn(move || {
                    for _ in 0..20 {
                        write_file(f, text.as_bytes(), PRIVATE_FILE).unwrap();
                    }
                });
            }
        });
        let end = fs::read_to_string(&f).unwrap();
        assert!(texts.contains(&end));
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn folders_made_private() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("a/b");
        create_dir(&d, PRIVATE_DIR).unwrap();
        assert_eq!(mode(&d), 0o700);
        assert_eq!(mode(&t.path().join("a")), 0o700);
        let open = t.path().join("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, Permissions::from_mode(0o755)).unwrap();
        tighten_dir(&open).unwrap();
        assert_eq!(mode(&open), 0o700);
        let link = t.path().join("link");
        symlink(&open, &link).unwrap();
        assert!(tighten_dir(&link).is_err());
    }

    #[test]
    fn canonical_paths_and_relations() {
        let t = tempfile::tempdir().unwrap();
        let real = t.path().canonicalize().unwrap();
        let home = real.join("home");
        fs::create_dir(&home).unwrap();
        symlink(&home, real.join("alias")).unwrap();
        assert_eq!(canonical(&t.path().join("alias")), home);
        // Missing parts are kept as written, after the resolved part.
        assert_eq!(canonical(&t.path().join("alias/b/c")), home.join("b/c"));
        let rel = |a: &str, b: &str| relation(&canonical(&real.join(a)), &canonical(&real.join(b)));
        assert_eq!(rel("alias", "home"), Some(Relation::Same));
        assert_eq!(rel("alias/b", "home"), Some(Relation::Inside));
        assert_eq!(rel("home", "alias/b"), Some(Relation::Contains));
        assert_eq!(rel("home", "homework"), None);
        // A link to a folder that does not exist yet, and a loop.
        symlink(real.join("later"), real.join("dangling")).unwrap();
        assert_eq!(canonical(&real.join("dangling/x")), real.join("later/x"));
        symlink(real.join("loop"), real.join("loop")).unwrap();
        let _ = canonical(&real.join("loop"));
    }

    #[test]
    fn shared_locations_refused() {
        let t = tempfile::tempdir().unwrap();
        let mine = t.path().join("mine");
        fs::create_dir(&mine).unwrap();
        fs::set_permissions(&mine, Permissions::from_mode(0o755)).unwrap();
        check_location(&mine.join("Sandboxes/later")).unwrap();
        let shared = t.path().join("shared");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, Permissions::from_mode(0o777)).unwrap();
        let e = check_location(&shared.join("Sandboxes")).unwrap_err();
        assert!(e.contains("other users"), "{e}");
        // Like /tmp: shared but sticky.
        fs::set_permissions(&shared, Permissions::from_mode(0o1777)).unwrap();
        check_location(&shared.join("Sandboxes")).unwrap();
    }
}
