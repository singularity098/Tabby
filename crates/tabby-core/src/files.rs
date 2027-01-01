//! Which files Tabby opens, which it imports, and what it saves as.
//!
//! Tab files (Guitar Pro, MusicXML) are *opened*: they are edited and can
//! be saved back. MIDI files and chiptunes are *imported*: their notes
//! become tab in a new, unsaved document, since there is no writing changes
//! back into a game's music.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use tablature::doc::{self, Document};

use crate::original::{self, Original};

/// What kind of file a path is to Tabby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A tab file Tabby can save back to.
    Tab,
    /// A tab file read only (Guitar Pro 3, 4, 6, 7, 8): saved as GP5.
    ReadOnlyTab,
    /// A MIDI file or chiptune, to import.
    Import,
    Unknown,
}

/// The user's home folder (`HOME`, or `USERPROFILE` on Windows).
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `path` for showing, with the home folder written `~`, as a shell does
/// (and a path in a network share as its smb:// URL).
pub fn tilde(path: &Path) -> String {
    if let Some(u) = share_url(path) {
        return u;
    }
    tilde_from(path, home().as_deref())
}

// ------------------------------------------------------ network shares

/// The smb:// URL of a path: itself if written as one, or the URL of a
/// path in a share that kio-fuse or GVfs mounted (see Chippy's
/// `chippy_core::smb`, which does the mounting).
pub fn share_url(p: &Path) -> Option<String> {
    #[cfg(feature = "import")]
    {
        chippy_core::smb::url_of(p)
    }
    #[cfg(not(feature = "import"))]
    {
        let _ = p;
        None
    }
}

/// Whether a path is written as an smb:// URL.
pub fn is_share_url(p: &Path) -> bool {
    p.to_str().is_some_and(|s| {
        s.split_once(':')
            .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("smb"))
    })
}

/// `p` whole, its links followed: as it is written everywhere else
/// (Windows' own answer starts with `\\?\`, which other programs and the
/// file dialogs don't take).
pub fn absolute(p: &Path) -> PathBuf {
    let Ok(full) = std::fs::canonicalize(p) else {
        return p.to_path_buf();
    };
    match full.to_str().and_then(plain).filter(|_| cfg!(windows)) {
        Some(s) => PathBuf::from(s),
        None => full,
    }
}

/// A path without Windows' `\\?\` (None: it has none).
fn plain(p: &str) -> Option<String> {
    let rest = p.strip_prefix(r"\\?\")?;
    match rest.strip_prefix(r"UNC\") {
        Some(share) => Some(format!(r"\\{share}")),
        None => rest.get(1..2).filter(|c| *c == ":").map(|_| rest.into()),
    }
}

/// Whether a path is on a network share.
pub fn is_remote(p: &Path) -> bool {
    is_share_url(p) || share_url(p).is_some()
}

/// Where to read a path: an smb:// URL's share mounted (as the desktop's
/// file manager would, with the logins it saved), or a path in a share
/// whose mount has moved mounted again; any other path as it is.
pub fn local(p: &Path) -> Result<PathBuf> {
    #[cfg(feature = "import")]
    {
        chippy_core::smb::local(p)
    }
    #[cfg(not(feature = "import"))]
    {
        if is_share_url(p) {
            anyhow::bail!("this build of Tabby can't open network shares");
        }
        Ok(p.to_path_buf())
    }
}

/// `path` with `home` written `~`.
pub fn tilde_from(path: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|h| path.strip_prefix(h).ok()) {
        if rest.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.to_string_lossy());
    }
    path.to_string_lossy().into_owned()
}

/// A path typed (or shown) with `~` for the home folder, made whole.
pub fn untilde(text: &str) -> PathBuf {
    let t = text.trim();
    let rest = if t == "~" {
        Some("")
    } else {
        t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\"))
    };
    match (rest, home()) {
        (Some(""), Some(h)) => h,
        (Some(rest), Some(h)) => h.join(rest),
        _ => PathBuf::from(t),
    }
}

/// The extensions opened.
pub fn open_extensions() -> Vec<&'static str> {
    doc::READS.to_vec()
}

/// The extensions imported.
pub fn import_extensions() -> Vec<&'static str> {
    #[cfg(feature = "import")]
    {
        chippy_tab::extensions()
    }
    #[cfg(not(feature = "import"))]
    {
        Vec::new()
    }
}

pub fn kind(path: &Path) -> Kind {
    let ext = doc::extension(&path.to_string_lossy());
    match ext.as_str() {
        "gp5" | "musicxml" | "mxl" | "xml" => Kind::Tab,
        "gp3" | "gp4" | "gpx" | "gp" | "ptb" | "gtp" | "tef" => Kind::ReadOnlyTab,
        e if import_extensions().contains(&e) => Kind::Import,
        _ => Kind::Unknown,
    }
}

/// Opens a tab file.
pub fn open(path: &Path) -> Result<Document> {
    open_with_original(path).map(|(d, _)| d)
}

/// Opens a tab file, with the original game music saved in it (in an
/// MXL, or after the end of a GP5) if there is some.
pub fn open_with_original(path: &Path) -> Result<(Document, Option<Original>)> {
    open_checked(path).map(|o| (o.doc, o.original))
}

/// A tab file opened.
pub struct Opened {
    pub doc: Document,
    /// The original game music saved in it, if there is some.
    pub original: Option<Original>,
    /// For the user, if the file's extension is wrong for what it holds
    /// (it was read as what it holds, but other programs may not open it).
    pub warning: Option<String>,
}

/// Opens a tab file as [`open_with_original`] does, noticing if it's
/// misnamed.
pub fn open_checked(path: &Path) -> Result<Opened> {
    let real = materialize(path)?;
    let data = std::fs::read(&real).map_err(|e| anyhow!("can't read {}: {e}", path.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (body, original) = match doc::extension(&name).as_str() {
        "mxl" => (&data[..], Original::from_zip(&data)),
        _ => original::split_gp5(&data),
    };
    let mut d = doc::read(&name, body).map_err(|e| anyhow!("{name}: {e}"))?;
    if d.info.title.trim().is_empty() {
        d.info.title = stem(path);
    }
    let warning = doc::misnamed(&name, body).map(|real| {
        let what = if d.format.is_empty() {
            doc::format_name(real)
        } else {
            &d.format
        };
        misnamed_warning(&name, what, real)
    });
    Ok(Opened {
        doc: d,
        original,
        warning,
    })
}

/// Tells the user file `name` holds format `what` (named), not what its
/// own extension says, and what to rename it (extension `real`).
pub fn misnamed_warning(name: &str, what: &str, real: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let ext = doc::extension(name);
    let named = if ext.is_empty() {
        "no extension".to_string()
    } else {
        format!(".{ext}")
    };
    format!(
        "This is really a {what} file, but it's named {named}: rename it {stem}.{real} so other programs can open it"
    )
}

/// Whether the original music can be kept in a file saved as `path`.
pub fn keeps_original(path: &Path) -> bool {
    matches!(
        doc::extension(&path.to_string_lossy()).as_str(),
        "gp5" | "mxl"
    )
}

/// One tune of a file that can be imported.
#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    pub sub: Option<u32>,
    pub title: String,
    pub length_ms: Option<u64>,
}

/// The tunes in a file to import (several for an NSF and the like).
pub fn tunes(path: &Path) -> Result<Vec<Tune>> {
    #[cfg(feature = "import")]
    {
        let real = materialize(path)?;
        Ok(chippy_tab::tunes(&real)?
            .into_iter()
            .map(|t| Tune {
                sub: t.sub,
                title: t.title,
                length_ms: t.length_ms,
            })
            .collect())
    }
    #[cfg(not(feature = "import"))]
    {
        let _ = path;
        Err(anyhow!("this build of Tabby can't import"))
    }
}

/// Imports tune `sub` as [`import`] does, keeping the original music
/// (for a chiptune or module) to play beside the tab.
pub fn import_with_original(path: &Path, sub: Option<u32>) -> Result<(Document, Option<Original>)> {
    let d = import(path, sub)?;
    let name = path.to_string_lossy();
    let o = if Original::playable(&name) {
        // A file in an archive: its copy, with the files beside it (a
        // mini PSF's library).
        Original::from_file(&materialize(path)?, sub).ok()
    } else {
        None
    };
    Ok((d, o))
}

/// Imports tune `sub` of a MIDI file or chiptune as tab.
pub fn import(path: &Path, sub: Option<u32>) -> Result<Document> {
    #[cfg(feature = "import")]
    {
        let real = materialize(path)?;
        let mut d = chippy_tab::import_document(&real, sub, None)?;
        if d.info.title.trim().is_empty() {
            d.info.title = stem(path);
        }
        Ok(d)
    }
    #[cfg(not(feature = "import"))]
    {
        let _ = (path, sub);
        Err(anyhow!("this build of Tabby can't import"))
    }
}

/// Saves the document in the format the path's extension names.
pub fn save(d: &Document, path: &Path) -> Result<()> {
    save_with_original(d, path, None)
}

/// Saves the document, with the original game music in it where the
/// format has room (GP5 and MXL; see [`crate::original`]).
pub fn save_with_original(d: &Document, path: &Path, original: Option<&Original>) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = to_bytes(d, &name, original)?;
    write_surely(path, &bytes).map_err(|e| anyhow!("can't write {}: {e}", path.display()))
}

/// Writes a file whole: beside it first, then put in its place, so that a
/// failure leaves the old one as it was (and nothing half written behind).
/// A link's file is written, not the link replaced, and who may read a file
/// stays as it was.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write(path, bytes, false)
}

/// [`write_whole`], waiting for it to be on the disk itself: a power cut
/// right after can't lose it.
pub fn write_surely(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write(path, bytes, true)
}

fn write(path: &Path, bytes: &[u8], sync: bool) -> std::io::Result<()> {
    let linked = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let real = linked
        .then(|| std::fs::canonicalize(path).ok())
        .flatten()
        .unwrap_or_else(|| path.to_path_buf());
    let mut tmp = real.clone().into_os_string();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
    let written = || {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, bytes)?;
        if sync {
            f.sync_all()?;
        }
        std::io::Result::Ok(())
    };
    let done = written().and_then(|()| {
        #[cfg(unix)]
        if let Ok(m) = std::fs::metadata(&real) {
            let _ = std::fs::set_permissions(&tmp, m.permissions());
        }
        std::fs::rename(&tmp, &real)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Where a song named `path` is saved: as typed when its extension says a
/// format, else with `.gp5` after it ("Mr. Brownstone" has a full stop, not
/// an extension).
pub fn with_extension(path: &Path) -> PathBuf {
    let ext = doc::extension(&path.to_string_lossy());
    let known = path.extension().is_some()
        && (kind(path) != Kind::Unknown || doc::WRITES.contains(&ext.as_str()));
    if known {
        return path.to_path_buf();
    }
    let mut p = path.as_os_str().to_os_string();
    p.push(".gp5");
    PathBuf::from(p)
}

/// The document written in the format `name`'s extension says, with the
/// original game music in it where the format has room.
pub fn to_bytes(d: &Document, name: &str, original: Option<&Original>) -> Result<Vec<u8>> {
    let mut bytes = doc::write(d, name).map_err(|e| anyhow!("{e}"))?;
    if let Some(o) = original {
        match doc::extension(name).as_str() {
            "gp5" => original::append_to_gp5(&mut bytes, o)?,
            "mxl" => bytes = original::add_to_mxl(&bytes, o)?,
            _ => {}
        }
    }
    Ok(bytes)
}

/// Where Save goes without asking: the file it came from, if Tabby can
/// write that format.
pub fn save_target(opened: Option<&Path>) -> Option<PathBuf> {
    let p = opened?;
    (kind(p) == Kind::Tab && in_archive(p).is_none()).then(|| p.to_path_buf())
}

/// A name to suggest for Save As: the file's own with `.gp5`, or the
/// title's.
pub fn suggest_name(d: &Document, opened: Option<&Path>, ext: &str) -> String {
    let stem = opened.map(stem).unwrap_or_else(|| {
        let t = d.info.title.trim();
        if t.is_empty() {
            "Untitled".into()
        } else {
            t.to_string()
        }
    });
    let clean: String = stem
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim();
    let clean = if clean.is_empty() { "Untitled" } else { clean };
    format!("{clean}.{ext}")
}

pub fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn home_is_a_tilde() {
        let h = Path::new("/home/me");
        assert_eq!(
            tilde_from(Path::new("/home/me/Tabs/a.gp5"), Some(h)),
            format!("~{}Tabs/a.gp5", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(tilde_from(Path::new("/home/me"), Some(h)), "~");
        assert_eq!(
            tilde_from(Path::new("/home/meow/x"), Some(h)),
            "/home/meow/x"
        );
        assert_eq!(tilde_from(Path::new("/srv/x"), None), "/srv/x");
    }

    use super::*;

    #[test]
    fn opens_saves_and_knows_kinds() {
        assert_eq!(kind(Path::new("a.gp5")), Kind::Tab);
        assert_eq!(kind(Path::new("a.GP4")), Kind::ReadOnlyTab);
        assert_eq!(kind(Path::new("a.txt")), Kind::Unknown);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("song.gp5");
        let mut d = Document::new();
        d.info.title = "Song".into();
        save(&d, &p).unwrap();
        assert_eq!(open(&p).unwrap().info.title, "Song");
        assert_eq!(save_target(Some(&p)), Some(p.clone()));
        assert_eq!(save_target(Some(Path::new("x.gp"))), None);
        assert_eq!(
            suggest_name(&d, Some(Path::new("/a/b.gpx")), "gp5"),
            "b.gp5"
        );
    }

    #[test]
    fn windows_paths_are_written_plainly() {
        let p = |s: &str| plain(s);
        assert_eq!(p(r"\\?\C:\Tabs\a.gp5").as_deref(), Some(r"C:\Tabs\a.gp5"));
        assert_eq!(p(r"\\?\UNC\nas\m\a").as_deref(), Some(r"\\nas\m\a"));
        assert_eq!(p(r"\\?\Volume{1}\a"), None);
        assert_eq!(p("/home/me/a.gp5"), None);
        let dir = tempfile::tempdir().unwrap();
        assert!(absolute(dir.path()).is_dir());
        assert_eq!(absolute(Path::new("gone.gp5")), Path::new("gone.gp5"));
    }

    #[test]
    fn names_keep_their_full_stops() {
        for (typed, saved) in [
            ("a/Song", "a/Song.gp5"),
            ("a/Mr. Brownstone", "a/Mr. Brownstone.gp5"),
            ("a/Song v1.2", "a/Song v1.2.gp5"),
            ("a.b/Song", "a.b/Song.gp5"),
            ("a/Song.GP5", "a/Song.GP5"),
            ("a/Song.mid", "a/Song.mid"),
            ("a/Song.txt", "a/Song.txt"),
            ("a/Song.gp4", "a/Song.gp4"),
        ] {
            assert_eq!(with_extension(Path::new(typed)), Path::new(saved));
        }
        let mut d = Document::new();
        d.info.title = "One\nTwo: \u{7}three".into();
        assert_eq!(suggest_name(&d, None, "gp5"), "OneTwo_ three.gp5");
        d.info.title = "\t".into();
        assert_eq!(suggest_name(&d, None, "mid"), "Untitled.mid");
    }

    #[test]
    fn writes_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        // Where it can't go: nothing half written stays behind.
        let taken = dir.path().join("taken.gp5");
        std::fs::create_dir_all(taken.join("full")).unwrap();
        assert!(save(&Document::new(), &taken).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let real = dir.path().join("real.gp5");
            let link = dir.path().join("link.gp5");
            std::fs::write(&real, "old").unwrap();
            std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink(&real, &link).unwrap();
            save(&Document::new(), &link).unwrap();
            assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
            assert!(open(&real).is_ok());
            let mode = std::fs::metadata(&real).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn misnamed_files_open_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("song.gp5");
        save(&Document::new(), &good).unwrap();
        assert_eq!(open_checked(&good).unwrap().warning, None);
        // A Guitar Pro 5 file named .gp3: read all the same, but told.
        let bad = dir.path().join("Song.gp3");
        std::fs::copy(&good, &bad).unwrap();
        let o = open_checked(&bad).unwrap();
        assert_eq!(o.doc.format, "Guitar Pro 5");
        assert_eq!(
            o.warning.as_deref(),
            Some("This is really a Guitar Pro 5 file, but it's named .gp3: rename it Song.gp5 so other programs can open it")
        );
    }
}

/// A file or folder in the file browser.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    pub kind: Kind,
    /// One of the tunes of a file holding several (`path` the file),
    /// listed when the browser goes into it: which.
    pub tune: Option<Option<u32>>,
}

/// The tunes of a file holding several (an NSF, a VGM with a track list),
/// which the browser goes into like a folder; None for any other file.
pub fn tune_list(p: &Path) -> Option<Vec<Tune>> {
    if kind(p) != Kind::Import || p.is_dir() {
        return None;
    }
    let t = tunes(p).ok()?;
    (t.len() > 1).then_some(t)
}

/// How a tune is listed: "3. Boss (1:42)".
pub fn tune_label(i: usize, t: &Tune) -> String {
    let len = t
        .length_ms
        .map(|ms| format!("  ({}:{:02})", ms / 60_000, ms / 1000 % 60))
        .unwrap_or_default();
    format!("{}. {}{len}", i + 1, t.title)
}

/// The line under a folder's listing: "2 folders, 5 files", or "12 tunes"
/// for a file of tunes gone into.
pub fn listing_status(entries: &[Entry]) -> String {
    let n = entries.len();
    if entries.iter().any(|e| e.tune.is_some()) {
        return format!("{n} tune{}", if n == 1 { "" } else { "s" });
    }
    let dirs = entries.iter().filter(|e| e.dir).count();
    let files = n - dirs;
    format!(
        "{dirs} folder{}, {files} file{}",
        if dirs == 1 { "" } else { "s" },
        if files == 1 { "" } else { "s" }
    )
}

/// A file's tunes as the browser lists them.
fn list_tunes(path: &Path, tunes: &[Tune]) -> Vec<Entry> {
    tunes
        .iter()
        .enumerate()
        .map(|(i, t)| Entry {
            path: path.to_path_buf(),
            name: tune_label(i, t),
            dir: false,
            kind: Kind::Import,
            tune: Some(t.sub),
        })
        .collect()
}

/// What's in a folder that Tabby can use: its folders, then the files it
/// opens or imports, each by name (case aside). Hidden ones are left out.
pub fn list_dir(dir: &Path) -> Result<Vec<Entry>> {
    if let Some(t) = tune_list(dir) {
        return Ok(list_tunes(dir, &t));
    }
    if let Some((archive, inside)) = in_archive(dir) {
        return list_archive(&archive, &inside);
    }
    let rd = std::fs::read_dir(dir).map_err(|e| anyhow!("can't read {}: {e}", dir.display()))?;
    let mut out: Vec<Entry> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let is_dir = std::fs::metadata(&path)
                .map(|m| m.is_dir())
                .unwrap_or(false)
                // An archive is browsed as a folder.
                || is_archive(&path);
            let kind = if is_dir { Kind::Unknown } else { kind(&path) };
            if !is_dir && kind == Kind::Unknown {
                return None;
            }
            Some(Entry {
                path,
                name,
                dir: is_dir,
                kind,
                tune: None,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

// ----------------------------------------------------------- archives

/// Whether a file is an archive the browser goes into as a folder (zip,
/// 7z, RAR, tar), as Chippy does.
pub fn is_archive(p: &Path) -> bool {
    #[cfg(feature = "import")]
    {
        chippy_core::archive::archive_kind(p).is_some()
    }
    #[cfg(not(feature = "import"))]
    {
        let _ = p;
        false
    }
}

/// Whether `p` is a file, on disk or inside an archive.
pub fn exists(p: &Path) -> bool {
    p.is_file() || in_archive(p).is_some_and(|(_, inside)| !inside.is_empty())
}

/// A path inside an archive (the archive's own path, then what's inside
/// it: `/music/Game.zip/Stage 1.nsf`): the archive on disk and the path
/// inside it ('/'-separated; "" the archive's top). None for anything
/// on disk itself.
pub fn in_archive(p: &Path) -> Option<(PathBuf, String)> {
    for a in p.ancestors() {
        if a.as_os_str().is_empty() {
            break;
        }
        match std::fs::metadata(a) {
            Ok(m) if m.is_file() => {
                if !is_archive(a) {
                    return None;
                }
                let inside = p
                    .strip_prefix(a)
                    .ok()?
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                return Some((a.to_path_buf(), inside));
            }
            // A folder on disk: nothing below it is in an archive.
            Ok(_) => return None,
            Err(_) => continue,
        }
    }
    None
}

/// Whether the browser can show `p`: a folder, an archive, a folder in
/// an archive, or a file holding several tunes (listing them).
pub fn is_folder(p: &Path) -> bool {
    if p.is_dir() {
        return true;
    }
    let folder = match in_archive(p) {
        Some((_, inside)) if inside.is_empty() => true,
        #[cfg(feature = "import")]
        Some((archive, inside)) => chippy_core::archive::list(&archive)
            .map(|l| l.iter().any(|e| e.is_dir && e.path == inside))
            .unwrap_or(false),
        _ => false,
    };
    folder || tune_list(p).is_some()
}

/// What's in folder `inside` of an archive, as [`list_dir`] lists a
/// folder (archives within archives left out).
fn list_archive(archive: &Path, inside: &str) -> Result<Vec<Entry>> {
    #[cfg(feature = "import")]
    {
        use chippy_core::archive;
        let all =
            archive::list(archive).map_err(|e| anyhow!("can't read {}: {e}", archive.display()))?;
        let mut out: Vec<Entry> = archive::children(&all, inside)
            .into_iter()
            .filter_map(|e| {
                let name = archive::name_of(&e.path).to_string();
                if name.starts_with('.') || name == "__MACOSX" {
                    return None;
                }
                let path = archive.join(&e.path);
                let kind = if e.is_dir { Kind::Unknown } else { kind(&path) };
                if !e.is_dir && kind == Kind::Unknown {
                    return None;
                }
                Some(Entry {
                    path,
                    name,
                    dir: e.is_dir,
                    kind,
                    tune: None,
                })
            })
            .collect();
        out.sort_by(|a, b| {
            b.dir
                .cmp(&a.dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }
    #[cfg(not(feature = "import"))]
    {
        let _ = inside;
        Err(anyhow!(
            "this build of Tabby can't read {}",
            archive.display()
        ))
    }
}

/// The most taken out of an archive beside the file asked for (the files
/// it may need, such as a mini PSF's library).
#[cfg(feature = "import")]
const BESIDE_LIMIT: u64 = 128 << 20;

/// A file on disk to read for `p`: `p` itself, or for a file in an
/// archive, a copy taken out into the temporary folder (with the files
/// beside it in the archive, which some formats need).
pub fn materialize(p: &Path) -> Result<PathBuf> {
    if p.is_file() {
        return Ok(p.to_path_buf());
    }
    let Some((archive, inside)) = in_archive(p) else {
        return Err(anyhow!("{} isn't there", p.display()));
    };
    extract(&archive, &inside)
}

#[cfg(feature = "import")]
fn extract(archive: &Path, inside: &str) -> Result<PathBuf> {
    use chippy_core::archive;
    use std::hash::{Hash, Hasher};
    let all =
        archive::list(archive).map_err(|e| anyhow!("can't read {}: {e}", archive.display()))?;
    let me = all
        .iter()
        .find(|e| !e.is_dir && e.path == inside)
        .ok_or_else(|| anyhow!("{inside} isn't in {}", archive.display()))?;
    let folder = archive::parent_of(inside).to_string();
    // A folder of its own for each folder of each archive (as it is now).
    let mut h = std::collections::hash_map::DefaultHasher::new();
    archive.hash(&mut h);
    folder.hash(&mut h);
    if let Ok(t) = std::fs::metadata(archive).and_then(|m| m.modified()) {
        t.hash(&mut h);
    }
    let dir = std::env::temp_dir()
        .join("tabby-archives")
        .join(format!("{:016x}", h.finish()));
    std::fs::create_dir_all(&dir).map_err(|e| anyhow!("can't write {}: {e}", dir.display()))?;
    let beside: Vec<_> = archive::children(&all, &folder)
        .into_iter()
        .filter(|e| !e.is_dir)
        .collect();
    let total: u64 = beside.iter().map(|e| e.size).sum();
    let take: Vec<&archive::ArchiveEntry> = if total <= BESIDE_LIMIT {
        beside.iter().collect()
    } else {
        vec![me]
    };
    for e in take {
        let out = dir.join(archive::name_of(&e.path));
        if out.metadata().is_ok_and(|m| m.len() == e.size) {
            continue;
        }
        let data = archive::read(archive, &e.path)
            .map_err(|err| anyhow!("can't read {} in {}: {err}", e.path, archive.display()))?;
        std::fs::write(&out, &data[..])
            .map_err(|err| anyhow!("can't write {}: {err}", out.display()))?;
    }
    Ok(dir.join(archive::name_of(inside)))
}

#[cfg(not(feature = "import"))]
fn extract(archive: &Path, _inside: &str) -> Result<PathBuf> {
    Err(anyhow!(
        "this build of Tabby can't read {}",
        archive.display()
    ))
}

/// Whether `name` holds every word of `query` (case aside).
pub fn matches(name: &str, query: &str) -> bool {
    let n = name.to_lowercase();
    query
        .split_whitespace()
        .all(|w| n.contains(&w.to_lowercase()))
}

/// Whether a search finds `name`, in the folders `folders` below the one
/// searched: every word of `query` is in the name or in one of those, and one
/// at least in the name itself (so a folder found doesn't bring all that is
/// in it), case aside. The words may come in any order.
pub fn matches_search(folders: &str, name: &str, query: &str) -> bool {
    let (folders, name) = (folders.to_lowercase(), name.to_lowercase());
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    words.iter().any(|w| name.contains(w))
        && words
            .iter()
            .all(|w| name.contains(w) || folders.contains(w))
}

/// The one of `folders` that `here` is in (the deepest, should they nest),
/// with its top as `here` writes it: what a search from `here` looks
/// through, rather than only below it.
pub fn search_root<'a>(here: &Path, folders: &'a [PathBuf]) -> Option<(&'a Path, PathBuf)> {
    // Shares compare by URL: their local folder may move.
    let key = |p: &Path| {
        share_url(p)
            .map(PathBuf::from)
            .unwrap_or_else(|| p.to_path_buf())
    };
    let at = key(here);
    let folder = folders
        .iter()
        .filter(|f| at.starts_with(key(f)))
        .max_by_key(|f| f.components().count())?;
    let top = here.ancestors().find(|a| key(a) == key(folder))?;
    Some((folder, top.to_path_buf()))
}

/// Where a search from `here` starts: inside an archive, the top of that
/// archive; else the top of the one of `folders` it is in ([`search_root`]),
/// else `here` itself.
pub fn search_top(here: &Path, folders: &[PathBuf]) -> PathBuf {
    if let Some((archive, _)) = in_archive(here) {
        return archive;
    }
    search_root(here, folders).map_or_else(|| here.to_path_buf(), |(_, top)| top)
}

/// Looks through every folder below `root` (a folder, or an archive or a
/// folder in one) for what Tabby reads (and folders) matching `query`
/// ([`matches_search`]), nearest first; `found` gets them a folder at a time and
/// returns false to stop. Archives met on the way are matched by name but
/// not looked into (big ones are slow to read).
pub fn search(root: &Path, query: &str, found: &mut dyn FnMut(Vec<Entry>) -> bool) {
    use std::collections::{HashSet, VecDeque};
    if query.trim().is_empty() {
        return;
    }
    // Each folder with the names of those down to it from `root`.
    let mut queue = VecDeque::from([(root.to_path_buf(), String::new())]);
    // Symlinked folders can loop.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    while let Some((dir, folders)) = queue.pop_front() {
        if !seen.insert(std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone())) {
            continue;
        }
        let Ok(entries) = list_dir(&dir) else {
            continue;
        };
        let mut hits = Vec::new();
        for e in entries {
            // (A folder that is a file on disk is an archive.)
            if e.dir && !e.path.is_file() {
                queue.push_back((e.path.clone(), format!("{folders}/{}", e.name)));
            }
            if matches_search(&folders, &e.name, query) {
                hits.push(e);
            }
        }
        if !hits.is_empty() && !found(hits) {
            return;
        }
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn searches_the_whole_folder_one_is_in() {
        let at = |p: &str, folders: &[&str]| {
            let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
            search_root(Path::new(p), &folders).map(|(_, top)| top)
        };
        let top = |p: &str| Some(PathBuf::from(p));
        assert_eq!(at("/m/Tabs/a/b", &["/m/Tabs"]), top("/m/Tabs"));
        assert_eq!(at("/m/Tabs/a/b", &["/m", "/m/Tabs/a"]), top("/m/Tabs/a"));
        assert_eq!(at("/m/Tabsets", &["/m/Tabs"]), None);
    }

    #[test]
    fn searches_below() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("Games/Mega");
        std::fs::create_dir_all(&sub).unwrap();
        save(&Document::new(), &sub.join("Boss Theme.gp5")).unwrap();
        save(&Document::new(), &dir.path().join("Other.gp5")).unwrap();
        std::fs::write(sub.join("notes boss.txt"), b"x").unwrap();
        let mut got = Vec::new();
        search(dir.path(), "boss THEME", &mut |h| {
            got.extend(h.into_iter().map(|e| e.name));
            true
        });
        assert_eq!(got, vec!["Boss Theme.gp5"]);
        assert!(matches("Mega Man 2.nsf", "man mega"));
        // Words of its folders count too, beside one of its own.
        let found = |query: &str| {
            let mut got = Vec::new();
            search(dir.path(), query, &mut |h| {
                got.extend(h.into_iter().map(|e| e.name));
                true
            });
            got
        };
        assert_eq!(found("theme games"), ["Boss Theme.gp5"]);
        assert_eq!(found("mega games"), ["Mega"]);
        assert_eq!(found("games"), ["Games"]);
    }

    #[cfg(feature = "import")]
    #[test]
    fn goes_into_zip_files() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let mut d = Document::new();
        d.info.title = "Zipped".into();
        let gp5 = to_bytes(&d, "a.gp5", None).unwrap();
        let zp = dir.path().join("Songs.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
        let opts: zip::write::SimpleFileOptions = Default::default();
        z.start_file("Game/Stage 1.gp5", opts).unwrap();
        z.write_all(&gp5).unwrap();
        z.start_file("Game/readme.txt", opts).unwrap();
        z.write_all(b"hi").unwrap();
        z.finish().unwrap();

        // The zip is listed as a folder, and gone into like one.
        let top = list_dir(dir.path()).unwrap();
        assert_eq!(top.len(), 1);
        assert!(top[0].dir && top[0].name == "Songs.zip");
        assert!(is_folder(&zp));
        let inside = list_dir(&zp).unwrap();
        assert_eq!(inside.len(), 1);
        assert!(inside[0].dir && inside[0].name == "Game");
        assert!(is_folder(&inside[0].path));
        let files = list_dir(&inside[0].path).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "Stage 1.gp5");
        let p = &files[0].path;
        assert_eq!(
            in_archive(p),
            Some((zp.clone(), "Game/Stage 1.gp5".to_string()))
        );
        assert_eq!(in_archive(dir.path()), None);
        // Opened from a copy; saved only somewhere else.
        assert_eq!(open(p).unwrap().info.title, "Zipped");
        assert_eq!(save_target(Some(p)), None);
        // A search from outside it doesn't look into it.
        let found = |root: &Path, query: &str| {
            let mut got = Vec::new();
            search(root, query, &mut |h| {
                got.extend(h.into_iter().map(|e| e.name));
                true
            });
            got
        };
        assert!(found(dir.path(), "stage").is_empty());
        assert_eq!(found(dir.path(), "songs"), vec!["Songs.zip"]);
        // From inside it, the whole of it is searched.
        let library = [dir.path().to_path_buf()];
        for here in [&zp, &inside[0].path] {
            let top = search_top(here, &library);
            assert_eq!(top, zp);
            assert_eq!(found(&top, "stage"), vec!["Stage 1.gp5"]);
        }
    }
}
