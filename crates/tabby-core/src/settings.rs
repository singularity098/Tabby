//! What Tabby remembers between runs: the theme, the SoundFont, the
//! playback options and the files opened lately. Kept as JSON in the
//! user's config folder (`~/.config/tabby/settings.json` on Linux, or
//! under `TABBY_HOME` when it is set).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The theme's name (Chippy's themes: "Iris", "Ember"...).
    pub theme: String,
    /// A folder of SF2 SoundFonts, and the file name of the one in use.
    pub soundfont_dir: Option<PathBuf>,
    pub soundfont: Option<String>,
    pub volume: f32,
    pub metronome: bool,
    pub count_in: bool,
    /// Notes typed are heard.
    pub audition: bool,
    /// Files opened lately, newest first.
    pub recent: Vec<PathBuf>,
    /// The folder the file dialogs start in.
    pub last_dir: Option<PathBuf>,
    pub fullscreen: bool,
    /// How much bigger than the system's size things are drawn.
    pub zoom: f32,
    /// Linux: Wayland itself rather than XWayland.
    pub native_wayland: bool,
    /// Desktop: starting Tabby again (or opening a file with it) brings the
    /// window already open to the front, and opens the file there, rather
    /// than opening a second window.
    pub single_instance: bool,
    /// A single click of the mouse opens a file in the file browser (else
    /// a double-click does). A finger always opens with a tap.
    pub single_click: bool,
    /// The tab's zoom.
    pub tab_scale: f32,
    /// Laid out on pages (else the screen view, the default: one sheet as
    /// wide as the window). Named anew (it was `page_view`) so that the
    /// screen view is where everyone starts.
    pub pages: bool,
    /// The paper pages are laid out on: "A4" or "Letter".
    pub paper: String,
    /// Standard notation shown.
    pub show_staff: bool,
    /// The tab shown (at least one of the two is).
    pub show_tab: bool,
    /// The file browser's folders.
    pub library: Vec<PathBuf>,
    /// Where the file browser was.
    pub browser_dir: Option<PathBuf>,
    /// The file browser shown (the desktop's left sidebar).
    pub browser_open: bool,
    /// How wide the file browser is (the desktop's; dragged by its edge).
    pub browser_width: f32,
    /// The track and song panel shown (the desktop's right sidebar).
    pub side_open: bool,
    /// Where the desktop's window was and how big (the size it has when
    /// not maximised), and whether it was maximised.
    pub window: Option<WindowPlace>,
    pub maximized: bool,
    /// The folder the file browser starts in (one of `library`).
    pub browser_home: Option<PathBuf>,
    /// The page view drawn dark (pages printed stay white).
    pub dark_pages: bool,
    /// What plays a song imported from game music: 0 the SoundFont, 1 the
    /// original music, 2 both.
    pub sound: u8,
    /// The song open last time brought back at start-up (with the cursor
    /// on the bar it was on), as Chippy brings back what was playing.
    pub reopen_last: bool,
    /// The song open when Tabby last ran.
    pub last_song: Option<LastSong>,
}

/// The song open when Tabby last ran: its file (the one it was opened
/// from, or imported from, and which tune), and where the cursor was.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LastSong {
    pub path: PathBuf,
    /// The tune imported, of a file holding several.
    pub sub: Option<u32>,
    pub track: usize,
    pub measure: usize,
}

/// A window's place on the screen: its top left corner in physical pixels
/// (None where the window system doesn't say, as on Wayland) and its size
/// inside, in the window's own (logical) pixels.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct WindowPlace {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
}

impl Settings {
    /// The page size of [`Settings::paper`].
    pub fn page(&self) -> crate::layout::Page {
        if self.paper.eq_ignore_ascii_case("letter") {
            crate::layout::Page::LETTER
        } else {
            crate::layout::Page::A4
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "Iris".into(),
            soundfont_dir: None,
            soundfont: None,
            volume: 0.8,
            metronome: false,
            count_in: false,
            audition: true,
            recent: Vec::new(),
            last_dir: None,
            fullscreen: false,
            zoom: 1.0,
            native_wayland: false,
            single_instance: true,
            single_click: true,
            tab_scale: 1.0,
            pages: false,
            paper: "A4".into(),
            show_staff: true,
            show_tab: true,
            library: Vec::new(),
            browser_dir: None,
            browser_open: true,
            browser_width: 280.0,
            side_open: true,
            window: None,
            maximized: false,
            browser_home: None,
            dark_pages: true,
            sound: 1,
            reopen_last: true,
            last_song: None,
        }
    }
}

/// The folder settings are kept in.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("TABBY_HOME") {
        return Some(PathBuf::from(h));
    }
    // Windows' portable zip: a folder beside tabby.exe.
    if cfg!(windows) {
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
        {
            let p = dir.join("tabby-settings");
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    directories::ProjectDirs::from("", "", "tabby").map(|d| d.config_dir().to_path_buf())
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Settings {
        Self::path().map_or_else(Settings::default, |p| Self::load_from(&p))
    }

    pub fn load_from(p: &Path) -> Settings {
        std::fs::read(p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            self.save_to(&p);
        }
    }

    pub fn save_to(&self, p: &Path) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // (Names that aren't Unicode can't be written there: without them,
        // or nothing would be kept at all.)
        let mut s = self.clone();
        let named = |p: &PathBuf| p.to_str().is_some();
        s.recent.retain(named);
        s.library.retain(named);
        for p in [
            &mut s.soundfont_dir,
            &mut s.last_dir,
            &mut s.browser_dir,
            &mut s.browser_home,
        ] {
            *p = p.take().filter(named);
        }
        s.last_song = s.last_song.filter(|l| named(&l.path));
        match serde_json::to_vec_pretty(&s) {
            Ok(b) => {
                // (Whole or not at all: half a file would lose them all.)
                if let Err(e) = crate::files::write_whole(p, &b) {
                    log::warn!("can't save settings: {e}");
                }
            }
            Err(e) => log::warn!("can't save settings: {e}"),
        }
    }

    /// Puts a file at the top of the recent ones.
    pub fn add_recent(&mut self, p: &Path) {
        self.recent.retain(|r| r != p);
        self.recent.insert(0, p.to_path_buf());
        self.recent.truncate(12);
        // The folder it is in: for one inside an archive, the archive's
        // (and for one on a network share, the last one stays).
        if let Some(d) = p.ancestors().skip(1).find(|d| d.is_dir()) {
            self.last_dir = Some(d.to_path_buf());
        }
    }

    /// The SoundFonts to choose from: those in the chosen folder, else
    /// those found where Linux distributions put them, and last the
    /// built-in one ([`builtin_soundfont`]), always there.
    pub fn soundfonts(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = &self.soundfont_dir {
            dirs.push(d.clone());
        } else {
            for d in [
                "/usr/share/sounds/sf2",
                "/usr/share/soundfonts",
                "/usr/share/sounds/sf3",
                "/usr/local/share/soundfonts",
            ] {
                dirs.push(PathBuf::from(d));
            }
            if let Some(h) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(h).join(".local/share/soundfonts"));
            }
        }
        let mut out = Vec::new();
        for d in dirs {
            if let Ok(rd) = std::fs::read_dir(&d) {
                let mut found: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2")))
                    .collect();
                found.sort();
                out.extend(found);
            }
        }
        out.push(builtin_soundfont());
        out
    }

    /// The SoundFont to play with: the one chosen, else the first found
    /// (the built-in one when there are none).
    pub fn soundfont_path(&self) -> Option<PathBuf> {
        let all = self.soundfonts();
        if let Some(name) = &self.soundfont {
            if name == crate::builtin_font::NAME {
                return Some(builtin_soundfont());
            }
            if let Some(p) = all
                .iter()
                .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == *name))
            {
                return Some(p.clone());
            }
            let p = PathBuf::from(name);
            if p.is_file() {
                return Some(p);
            }
        }
        all.into_iter().next()
    }
}

/// The built-in SoundFont, as it is listed among the SoundFonts found: a
/// path that is only its name.
pub fn builtin_soundfont() -> PathBuf {
    PathBuf::from(crate::builtin_font::NAME)
}

pub fn is_builtin_soundfont(p: &std::path::Path) -> bool {
    p.as_os_str() == crate::builtin_font::NAME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.json");
        let mut s = Settings {
            theme: "Ember".into(),
            ..Default::default()
        };
        s.add_recent(&dir.path().join("a.gp5"));
        s.save_to(&p);
        let back = Settings::load_from(&p);
        assert_eq!(back, s);
        assert_eq!(back.last_dir.as_deref(), Some(dir.path()));
        // Not inside an archive, nor on a share: dialogs can't start there.
        s.add_recent(&dir.path().join("Game.zip/inside/a.gp5"));
        assert_eq!(s.last_dir.as_deref(), Some(dir.path()));
        s.add_recent(Path::new("smb://nas/music/a.gp5"));
        assert_eq!(s.last_dir.as_deref(), Some(dir.path()));
        // Unknown or missing fields don't stop it loading.
        std::fs::write(&p, br#"{"theme":"Abyss","whatever":1}"#).unwrap();
        assert_eq!(Settings::load_from(&p).theme, "Abyss");
        assert_eq!(Settings::load_from(&p).volume, 0.8);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_isnt_unicode_doesnt_lose_the_rest() {
        use std::os::unix::ffi::OsStringExt;
        let dir = tempfile::tempdir().unwrap();
        // "Motörhead.gp3" as named on an old system.
        let old = std::ffi::OsString::from_vec(b"Mot\xf6rhead.gp3".to_vec());
        let mut s = Settings {
            theme: "Ember".into(),
            ..Settings::default()
        };
        s.add_recent(&dir.path().join("a.gp5"));
        s.add_recent(&dir.path().join(old));
        let p = dir.path().join("settings.json");
        s.save_to(&p);
        let back = Settings::load_from(&p);
        assert_eq!(back.theme, "Ember");
        assert_eq!(back.recent, vec![dir.path().join("a.gp5")]);
    }
}
