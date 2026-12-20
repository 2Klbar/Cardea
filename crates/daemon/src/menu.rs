//! Host menu entries of sandbox apps (`~/.local/share/applications/cardea-<id>-<app>.desktop`) and their icons.
//!
//! An icon comes from inside a sandbox: it is size-checked, then rasterised or re-encoded to PNG here (F12). Only
//! PNGs are written on the host; SVGs are rendered by `resvg`, which runs no script and loads nothing external.
//! Every icon built here is 256 px and carries the Cardea badge bottom right, so a sandboxed app is told from a
//! host install of the same app. A sandbox's own icon (its letter on its colour) goes on its fallback entry, which
//! every window that matches none of its apps takes (see `wayland`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cardea_core::apps;
use cardea_core::model::Config;
use cardea_engine::files;
use resvg::{tiny_skia, usvg};

use crate::paths::Paths;

/// Largest icon file read from a sandbox.
const MAX_ICON_BYTES: usize = 1 << 20;
/// An `.svgz` may unpack to at most this much (security U10: a small file must not fill the daemon's memory).
const MAX_SVGZ_BYTES: u64 = 10 << 20;
/// Side of the PNG written on the host.
const ICON_PX: u32 = 256;

/// Cardea's logo, drawn small on every icon built here.
const BADGE: &[u8] = include_bytes!("../../../assets/logo/cardea-app.svg");
/// Space between the badge and the icon's edges, in pixels of the 256 px icon.
const BADGE_MARGIN: f32 = 6.0;
/// A sandbox's colour when it has no icon of its own (the manager's grey).
const DEFAULT_COLOR: &str = "#6b7280";

/// An app's icon, badged. The `.badged` name tells it from an icon of 1.1 or before, which had no badge.
pub fn icon_path(paths: &Paths, sandbox: &str, app: &str) -> PathBuf {
    paths.icons.join(sandbox).join(format!("{app}.badged.png"))
}

/// An app's icon from before the badge: removed, so the next start builds the badged one.
fn legacy_icon_path(paths: &Paths, sandbox: &str, app: &str) -> PathBuf {
    paths.icons.join(sandbox).join(format!("{app}.png"))
}

/// A sandbox's letter and colour: its own icon, else the first letter of its name on grey.
fn sandbox_look(c: &Config) -> (char, String) {
    let first = |s: &str| {
        s.chars()
            .find(|ch| ch.is_alphanumeric())
            .and_then(|ch| ch.to_uppercase().next())
            .unwrap_or('?')
    };
    match &c.icon {
        Some(i) => (first(&i.letter), i.color.to_lowercase()),
        None => (first(&c.name), DEFAULT_COLOR.to_owned()),
    }
}

/// The sandbox's icon, named after its letter and colour, so a change gives a new file (and desktops that cache
/// icons by path show the new one).
pub fn sandbox_icon_path(paths: &Paths, c: &Config) -> PathBuf {
    let (letter, color) = sandbox_look(c);
    paths.icons.join(&c.id).join(format!(
        "sandbox-{}-{:x}.badged.png",
        color.trim_start_matches('#'),
        letter as u32
    ))
}

/// Writes `bytes` (the icon file at `source` in the sandbox) as a PNG at `target`.
pub fn save_icon(target: &Path, source: &str, bytes: &[u8]) -> Result<(), String> {
    let png = rasterize(source, bytes)?;
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    files::write_file(target, &png, files::PUBLIC_FILE).map_err(|e| e.to_string())
}

fn rasterize(source: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut pixmap = render(source, bytes)?;
    badge(&mut pixmap)?;
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// The icon at 256 px: an SVG rendered, a PNG scaled up or down.
fn render(source: &str, bytes: &[u8]) -> Result<tiny_skia::Pixmap, String> {
    if bytes.len() > MAX_ICON_BYTES {
        return Err("the icon is larger than 1 MiB".into());
    }
    let pixmap = if source.ends_with(".svg") || source.ends_with(".svgz") {
        let unpacked;
        let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
            unpacked = gunzip(bytes)?;
            &unpacked[..]
        } else {
            bytes
        };
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
            .map_err(|e| format!("not an SVG: {e}"))?;
        let size = tree.size();
        let scale = ICON_PX as f32 / size.width().max(size.height());
        let mut pixmap = tiny_skia::Pixmap::new(ICON_PX, ICON_PX).ok_or("cannot make the image")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        pixmap
    } else {
        let png = tiny_skia::Pixmap::decode_png(bytes).map_err(|e| format!("not a PNG: {e}"))?;
        if png.width() > 1024 || png.height() > 1024 {
            return Err("the icon is larger than 1024 pixels".into());
        }
        let scale = ICON_PX as f32 / png.width().max(png.height()) as f32;
        let mut pixmap = tiny_skia::Pixmap::new(ICON_PX, ICON_PX).ok_or("cannot make the image")?;
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        pixmap.draw_pixmap(
            0,
            0,
            png.as_ref(),
            &paint,
            tiny_skia::Transform::from_scale(scale, scale),
            None,
        );
        pixmap
    };
    Ok(pixmap)
}

/// Draws Cardea's logo at a third of the side, bottom right.
fn badge(p: &mut tiny_skia::Pixmap) -> Result<(), String> {
    let tree =
        usvg::Tree::from_data(BADGE, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let side = p.width() as f32 / 3.0;
    let size = tree.size();
    let scale = side / size.width().max(size.height());
    let at = p.width() as f32 - side - BADGE_MARGIN;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, at, at),
        &mut p.as_mut(),
    );
    Ok(())
}

/// The sandbox's icon as a PNG: its letter, white, on a rounded square of its colour, with the badge. The letter
/// is drawn from a sans-serif font of this computer; without any font, the square stays plain.
pub fn sandbox_icon(c: &Config) -> Result<Vec<u8>, String> {
    let (letter, color) = sandbox_look(c);
    let valid = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    let color = if valid {
        color
    } else {
        DEFAULT_COLOR.to_owned()
    };
    let side = ICON_PX as f32;
    let tile = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"><rect width="{side}" height="{side}" rx="{}" fill="{color}"/></svg>"#,
        (side / 4.5).round()
    );
    let mut pixmap = render("tile.svg", tile.as_bytes())?;
    if let Some(path) = letter_path(letter, side) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(tiny_skia::Color::WHITE);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
    }
    badge(&mut pixmap)?;
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// A glyph outline as a tiny-skia path.
struct Outline(tiny_skia::PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// `letter` from a bold sans-serif font of this computer, centred in a `side` square at the manager's size (46 %
/// of the side per em).
fn letter_path(letter: char, side: f32) -> Option<tiny_skia::Path> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let family_names = [
        "Noto Sans",
        "DejaVu Sans",
        "Liberation Sans",
        "Cantarell",
        "Ubuntu",
        "Inter",
    ];
    let families = family_names
        .iter()
        .map(|n| fontdb::Family::Name(n))
        .chain([fontdb::Family::SansSerif]);
    let id = families
        .filter_map(|f| {
            db.query(&fontdb::Query {
                families: &[f],
                weight: fontdb::Weight::BOLD,
                ..Default::default()
            })
        })
        .next()
        .or_else(|| db.faces().next().map(|f| f.id))?;
    db.with_face_data(id, |data, index| {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        let glyph = face.glyph_index(letter)?;
        let mut outline = Outline(tiny_skia::PathBuilder::new());
        let bbox = face.outline_glyph(glyph, &mut outline)?;
        let path = outline.0.finish()?;
        let scale = side * 0.46 / f32::from(face.units_per_em());
        let width = f32::from(bbox.x_max - bbox.x_min) * scale;
        let height = f32::from(bbox.y_max - bbox.y_min) * scale;
        // Font units go up; pixels go down.
        let tx = (side - width) / 2.0 - f32::from(bbox.x_min) * scale;
        let ty = (side - height) / 2.0 + f32::from(bbox.y_max) * scale;
        path.transform(tiny_skia::Transform::from_row(
            scale, 0.0, 0.0, -scale, tx, ty,
        ))
    })?
}

/// A gzip-compressed SVG, unpacked up to [`MAX_SVGZ_BYTES`].
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_SVGZ_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("not a compressed SVG: {e}"))?;
    if out.len() as u64 > MAX_SVGZ_BYTES {
        return Err("the compressed icon unpacks to more than 10 MiB".into());
    }
    Ok(out)
}

/// Makes the menu entries match the sandbox's apps that ask for one or open links; removes the others of this
/// sandbox. With `mime` (off in tests), a scheme with no default handler on the host gets this sandbox's app.
pub fn sync(paths: &Paths, c: &Config, mime: bool) -> std::io::Result<()> {
    fs::create_dir_all(&paths.applications)?;
    let cardea = std::env::current_exe()?;
    let mut wanted = Vec::new();
    for a in c
        .apps
        .iter()
        .filter(|a| a.desktop_entry || !a.schemes.is_empty())
    {
        let name = apps::menu_file(&c.id, &a.id);
        let icon = icon_path(paths, &c.id, &a.id);
        let text = apps::menu_entry(c, a, &cardea, icon.exists().then_some(icon.as_path()));
        let file = paths.applications.join(&name);
        if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            files::write_file(&file, text.as_bytes(), files::PUBLIC_FILE)?;
        }
        wanted.push(name);
    }
    // Windows that match none of the apps take the sandbox's fallback entry (`wayland`).
    if c.capabilities.wayland {
        let name = apps::fallback_file(&c.id);
        let icon = sandbox_icon_path(paths, c);
        if !icon.exists() {
            let dir = paths.icons.join(&c.id);
            fs::create_dir_all(&dir)?;
            match sandbox_icon(c) {
                Ok(png) => {
                    // The sandbox's icons of an earlier letter or colour.
                    for old in fs::read_dir(&dir)?.flatten() {
                        let n = old.file_name().to_string_lossy().into_owned();
                        if n.starts_with("sandbox-") && n.ends_with(".png") {
                            let _ = fs::remove_file(old.path());
                        }
                    }
                    files::write_file(&icon, &png, files::PUBLIC_FILE)?;
                }
                Err(e) => eprintln!("cardea daemon: icon of the sandbox {}: {e}", c.id),
            }
        }
        let text = apps::fallback_entry(c, &cardea, icon.exists().then_some(icon.as_path()));
        let file = paths.applications.join(&name);
        if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            files::write_file(&file, text.as_bytes(), files::PUBLIC_FILE)?;
        }
        wanted.push(name);
    }
    for a in &c.apps {
        let _ = fs::remove_file(legacy_icon_path(paths, &c.id, &a.id));
    }
    let dropped = remove_except(paths, &c.id, &wanted, mime)?;
    let with_schemes: Vec<_> = c.apps.iter().filter(|a| !a.schemes.is_empty()).collect();
    if mime && (dropped || !with_schemes.is_empty()) {
        update_database(paths);
    }
    if mime {
        for a in with_schemes {
            for s in &a.schemes {
                // A host app or another sandbox already handling it is only reported, never replaced.
                if default_handler(s).is_none() {
                    let _ = Command::new("xdg-mime")
                        .arg("default")
                        .arg(apps::menu_file(&c.id, &a.id))
                        .arg(format!("x-scheme-handler/{s}"))
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
        }
    }
    Ok(())
}

/// Rebuilds `mimeinfo.cache`, which `xdg-mime` reads: after an entry with schemes appears, and after one goes (else
/// the cache still names it as a handler).
fn update_database(paths: &Paths) {
    let _ = Command::new("update-desktop-database")
        .arg(&paths.applications)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The menu entry (file name) the desktop opens `<scheme>:` links with; `None` when none is set or `xdg-mime` is
/// missing.
pub fn default_handler(scheme: &str) -> Option<String> {
    let out = Command::new("xdg-mime")
        .args(["query", "default"])
        .arg(format!("x-scheme-handler/{scheme}"))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// The sandbox a Cardea menu entry belongs to.
pub fn owner(paths: &Paths, file: &str) -> Option<String> {
    if !file.starts_with("cardea-") || file.contains('/') {
        return None;
    }
    let text = fs::read_to_string(paths.applications.join(file)).ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("X-Cardea-Sandbox="))
        .map(str::to_owned)
}

/// Removes `file` from the handlers of `<scheme>:` in `~/.config/mimeapps.list`, so the desktop falls back to
/// another one (`xdg-mime` has no "unset").
fn forget_handler(paths: &Paths, scheme: &str, file: &str) -> std::io::Result<()> {
    let list = paths.autostart.with_file_name("mimeapps.list");
    let Ok(text) = fs::read_to_string(&list) else {
        return Ok(());
    };
    let key = format!("x-scheme-handler/{scheme}=");
    let mut out = String::new();
    for line in text.lines() {
        match line.strip_prefix(&key) {
            Some(v) => {
                let rest: Vec<&str> = v
                    .split(';')
                    .filter(|e| !e.is_empty() && *e != file)
                    .collect();
                if !rest.is_empty() {
                    out += &format!("{key}{};\n", rest.join(";"));
                }
            }
            None => {
                out += line;
                out.push('\n');
            }
        }
    }
    if out != text {
        use std::os::unix::fs::PermissionsExt;
        // Your file: its mode stays.
        let mode =
            fs::metadata(&list).map_or(files::PUBLIC_FILE, |m| m.permissions().mode() & 0o7777);
        files::write_file(&list, out.as_bytes(), mode)?;
    }
    Ok(())
}

/// The tray's login entry (`~/.config/autostart/cardea-tray.desktop`), present when `on`.
pub fn tray_autostart(paths: &Paths, on: bool) -> std::io::Result<()> {
    let file = paths.autostart.join("cardea-tray.desktop");
    if !on {
        return match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let tray = crate::terminal::cardea().with_file_name("cardea-tray");
    let exec = if tray.is_file() {
        tray
    } else {
        PathBuf::from("cardea-tray")
    };
    fs::create_dir_all(&paths.autostart)?;
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Cardea tray\nComment=Sandboxes in the tray\nExec=\"{}\"\nIcon=cardea\n\
         X-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
        exec.display()
    );
    files::write_file(&file, text.as_bytes(), files::PUBLIC_FILE)
}

/// Removes every menu entry and icon of a sandbox.
pub fn remove_all(paths: &Paths, sandbox: &str, mime: bool) -> std::io::Result<()> {
    if remove_except(paths, sandbox, &[], mime)? && mime {
        update_database(paths);
    }
    match fs::remove_dir_all(paths.icons.join(sandbox)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// An entry belongs to a sandbox by its `X-Cardea-Sandbox` line, not its file name (`a` and `a-b` share a prefix).
/// A default handler left pointing at a removed entry is reset, only if it still names it. True when a removed
/// entry handled schemes.
fn remove_except(
    paths: &Paths,
    sandbox: &str,
    keep: &[String],
    mime: bool,
) -> std::io::Result<bool> {
    let Ok(dir) = fs::read_dir(&paths.applications) else {
        return Ok(false);
    };
    let mut dropped = false;
    let mark = format!("\nX-Cardea-Sandbox={sandbox}\n");
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with("cardea-") || !name.ends_with(".desktop") || keep.contains(&name) {
            continue;
        }
        let Ok(text) = fs::read_to_string(e.path()) else {
            continue;
        };
        if !text.contains(&mark) {
            continue;
        }
        fs::remove_file(e.path())?;
        let schemes = text
            .lines()
            .filter_map(|l| l.strip_prefix("MimeType="))
            .flat_map(|v| v.split(';'))
            .filter_map(|m| m.strip_prefix("x-scheme-handler/"));
        for s in schemes {
            dropped = true;
            if mime && default_handler(s).as_deref() == Some(name.as_str()) {
                forget_handler(paths, s, &name)?;
            }
        }
    }
    Ok(dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cardea_core::apps::Detected;
    use cardea_core::builtin;
    use cardea_core::model::Toolkit;

    fn paths(root: &Path) -> Paths {
        Paths {
            config: root.join("c"),
            data: root.join("d"),
            runtime: root.join("r"),
            sandboxes: root.join("s"),
            home: root.to_path_buf(),
            podman: root.join("p"),
            applications: root.join("applications"),
            icons: root.join("icons"),
            autostart: root.join("autostart"),
        }
    }

    fn config(id: &str, apps: &[&str]) -> Config {
        let mut c = builtin::profile("empty").unwrap();
        c.id = id.into();
        c.apps = apps
            .iter()
            .map(|a| {
                Detected {
                    id: (*a).into(),
                    name: a.to_uppercase(),
                    exec: vec![(*a).into()],
                    toolkit: Toolkit::Qt,
                    icon: None,
                    wm_class: None,
                }
                .app()
            })
            .collect();
        c
    }

    #[test]
    fn entries_follow_the_apps_of_their_sandbox_only() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        sync(&p, &config("a", &["x", "y"]), false).unwrap();
        sync(&p, &config("a-b", &["x"]), false).unwrap();
        let list = || {
            let mut v: Vec<String> = fs::read_dir(&p.applications)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        // Each sandbox with Wayland also has its fallback entry.
        assert_eq!(
            list(),
            [
                "cardea-a-b-x.desktop",
                "cardea-a-b.sandbox.desktop",
                "cardea-a-x.desktop",
                "cardea-a-y.desktop",
                "cardea-a.sandbox.desktop"
            ]
        );
        sync(&p, &config("a", &["y"]), false).unwrap();
        assert_eq!(
            list(),
            [
                "cardea-a-b-x.desktop",
                "cardea-a-b.sandbox.desktop",
                "cardea-a-y.desktop",
                "cardea-a.sandbox.desktop"
            ]
        );
        let fallback = fs::read_to_string(p.applications.join("cardea-a.sandbox.desktop")).unwrap();
        assert!(
            fallback.contains("NoDisplay=true\n") && fallback.contains("\nIcon="),
            "{fallback}"
        );
        remove_all(&p, "a", false).unwrap();
        assert_eq!(
            list(),
            ["cardea-a-b-x.desktop", "cardea-a-b.sandbox.desktop"]
        );
        // Without Wayland, no window: no fallback entry.
        let mut c = config("a-b", &["x"]);
        c.capabilities.wayland = false;
        sync(&p, &c, false).unwrap();
        assert_eq!(list(), ["cardea-a-b-x.desktop"]);
    }

    /// Every icon built here carries the badge bottom right and is 256 px.
    #[test]
    fn icons_carry_the_badge() {
        let t = tempfile::tempdir().unwrap();
        let target = t.path().join("a.png");
        let white = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#fff"/></svg>"##;
        save_icon(&target, "/w.svg", white).unwrap();
        let p = tiny_skia::Pixmap::decode_png(&fs::read(&target).unwrap()).unwrap();
        let at = |x: u32, y: u32| p.pixel(x, y).unwrap();
        let is_white = |px: tiny_skia::PremultipliedColorU8| {
            (px.red(), px.green(), px.blue(), px.alpha()) == (255, 255, 255, 255)
        };
        assert!((0..128).all(|i| is_white(at(i, i)) && is_white(at(127 - i, i))));
        // The badge's dark tile, in the bottom-right third.
        assert!(!is_white(at(256 - 6 - 42, 256 - 6 - 42)));
        // A small PNG comes out 256 px too.
        let small = tiny_skia::Pixmap::new(32, 32)
            .unwrap()
            .encode_png()
            .unwrap();
        save_icon(&target, "/s.png", &small).unwrap();
        let p = tiny_skia::Pixmap::decode_png(&fs::read(&target).unwrap()).unwrap();
        assert_eq!((p.width(), p.height()), (256, 256));
        assert!(p.pixel(256 - 48, 256 - 48).unwrap().alpha() > 0);
    }

    #[test]
    fn the_sandbox_icon() {
        let mut c = config("box", &[]);
        c.icon = Some(cardea_core::model::Icon {
            letter: "W".into(),
            color: "#0055aa".into(),
        });
        let png = sandbox_icon(&c).unwrap();
        let p = tiny_skia::Pixmap::decode_png(&png).unwrap();
        assert_eq!((p.width(), p.height()), (256, 256));
        // The colour in a corner of the tile, inside its rounding; the badge bottom right.
        let px = p.pixel(40, 20).unwrap();
        assert_eq!((px.red(), px.green(), px.blue()), (0x00, 0x55, 0xaa));
        assert_ne!(p.pixel(256 - 48, 256 - 48).unwrap(), px);
        // Named after its letter and colour: another look, another file.
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let first = sandbox_icon_path(&paths, &c);
        c.icon.as_mut().unwrap().color = "#aa0000".into();
        assert_ne!(sandbox_icon_path(&paths, &c), first);
        assert!(first.ends_with("box/sandbox-0055aa-57.badged.png"));
    }

    #[test]
    fn forgetting_a_handler_keeps_the_others() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        let list = t.path().join("mimeapps.list");
        fs::write(
            &list,
            "[Default Applications]\nx-scheme-handler/claude=cardea-a-x.desktop\ntext/plain=kate.desktop\n\
             [Added Associations]\nx-scheme-handler/claude=other.desktop;cardea-a-x.desktop;\n",
        )
        .unwrap();
        forget_handler(&p, "claude", "cardea-a-x.desktop").unwrap();
        assert_eq!(
            fs::read_to_string(&list).unwrap(),
            "[Default Applications]\ntext/plain=kate.desktop\n[Added Associations]\n\
             x-scheme-handler/claude=other.desktop;\n"
        );
    }

    #[test]
    fn scheme_apps_get_an_entry_even_off_the_menu() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        let mut c = config("a", &["x"]);
        c.apps[0].desktop_entry = false;
        c.apps[0].schemes = vec!["claude".into()];
        sync(&p, &c, false).unwrap();
        let text = fs::read_to_string(p.applications.join("cardea-a-x.desktop")).unwrap();
        assert!(
            text.contains("MimeType=x-scheme-handler/claude;") && text.contains("NoDisplay=true")
        );
        assert_eq!(owner(&p, "cardea-a-x.desktop").as_deref(), Some("a"));
        assert_eq!(owner(&p, "../x.desktop"), None);
    }

    #[test]
    fn tray_login_entry() {
        let t = tempfile::tempdir().unwrap();
        let p = paths(t.path());
        tray_autostart(&p, true).unwrap();
        let text = fs::read_to_string(p.autostart.join("cardea-tray.desktop")).unwrap();
        assert!(
            text.contains("Exec=\"") && text.contains("cardea-tray\""),
            "{text}"
        );
        tray_autostart(&p, false).unwrap();
        tray_autostart(&p, false).unwrap();
        assert!(!p.autostart.join("cardea-tray.desktop").exists());
    }

    #[test]
    fn icons_become_pngs() {
        let t = tempfile::tempdir().unwrap();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="8" fill="#f00"/></svg>"##;
        let target = t.path().join("i/a.png");
        save_icon(&target, "/usr/share/icons/hicolor/scalable/apps/a.svg", svg).unwrap();
        let png = fs::read(&target).unwrap();
        let back = tiny_skia::Pixmap::decode_png(&png).unwrap();
        assert_eq!((back.width(), back.height()), (256, 256));
        // A PNG is decoded and written again; anything else is refused.
        save_icon(&target, "/x.png", &png).unwrap();
        assert!(save_icon(&target, "/x.png", b"<script>").is_err());
        // F12: scripts and external references in an SVG are never run nor loaded.
        let hostile = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="8" height="8">
            <script>alert(1)</script><image xlink:href="file:///etc/passwd" width="8" height="8"/>
            <rect width="8" height="8" fill="#00f"/></svg>"##;
        save_icon(&target, "/x.svg", hostile).unwrap();
        assert!(save_icon(&target, "/x.svg", &vec![b' '; MAX_ICON_BYTES + 1]).is_err());
    }

    /// U10: an `.svgz` is unpacked, but never beyond 10 MiB.
    #[test]
    fn svgz_unpacked_with_a_cap() {
        use std::io::Write;
        let gz = |data: &[u8]| {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            e.write_all(data).unwrap();
            e.finish().unwrap()
        };
        let t = tempfile::tempdir().unwrap();
        let target = t.path().join("a.png");
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>"##;
        save_icon(&target, "/a.svgz", &gz(svg)).unwrap();
        let mut bomb = b"<svg xmlns=\"http://www.w3.org/2000/svg\">".to_vec();
        bomb.resize(11 << 20, b' ');
        let packed = gz(&bomb);
        assert!(packed.len() < MAX_ICON_BYTES);
        let e = save_icon(&target, "/b.svgz", &packed).unwrap_err();
        assert!(e.contains("10 MiB"), "{e}");
    }
}
