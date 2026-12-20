//! The desktop's own file window (KDE's on Plasma, GNOME's on GNOME), through the XDG desktop portal: to import or
//! export a profile and to choose where new sandboxes go. The manager runs on your computer, never in a sandbox, so
//! this opens nothing to a sandbox. Typed paths keep working.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What a file window is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A profile file to import.
    Import,
    /// Where to save this profile.
    Export(String),
    /// The folder for new sandboxes.
    Location,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    Chosen(String),
    Cancelled,
    /// No portal answered: the window never showed.
    Unavailable,
}

/// A portal that answers shows its window; an answer this fast means none did.
const NO_WINDOW: Duration = Duration::from_millis(300);

pub async fn pick(what: Pick) -> Picked {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let started = Instant::now();
    let dialog = rfd::AsyncFileDialog::new();
    let chosen = match &what {
        Pick::Import => {
            dialog
                .set_title("Import a profile")
                .add_filter("Cardea profile", &["json"])
                .set_directory(home.join("Downloads"))
                .pick_file()
                .await
        }
        Pick::Export(id) => {
            dialog
                .set_title("Export the profile")
                .add_filter("Cardea profile", &["json"])
                .set_directory(&home)
                .set_file_name(format!("{id}.json"))
                .save_file()
                .await
        }
        Pick::Location => {
            dialog
                .set_title("Folder for new sandboxes")
                .set_directory(&home)
                .pick_folder()
                .await
        }
    };
    match chosen {
        Some(f) => Picked::Chosen(f.path().display().to_string()),
        None if started.elapsed() < NO_WINDOW => Picked::Unavailable,
        None => Picked::Cancelled,
    }
}
