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
        "gp3" | "gp4" | "gpx" | "gp" => Kind::ReadOnlyTab,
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
    let data = std::fs::read(path).map_err(|e| anyhow!("can't read {}: {e}", path.display()))?;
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
    Ok((d, original))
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
        Ok(chippy_tab::tunes(path)?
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
        Original::from_file(path, sub).ok()
    } else {
        None
    };
    Ok((d, o))
}

/// Imports tune `sub` of a MIDI file or chiptune as tab.
pub fn import(path: &Path, sub: Option<u32>) -> Result<Document> {
    #[cfg(feature = "import")]
    {
        let mut d = chippy_tab::import_document(path, sub, None)?;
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
    // Written beside it first, so a failure leaves the old file whole.
    let tmp = path.with_extension(format!("{}.part", doc::extension(&name)));
    std::fs::write(&tmp, &bytes).map_err(|e| anyhow!("can't write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| anyhow!("can't write {}: {e}", path.display()))?;
    Ok(())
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
    (kind(p) == Kind::Tab).then(|| p.to_path_buf())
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
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    format!("{clean}.{ext}")
}

pub fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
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
}

/// A file or folder in the file browser.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    pub kind: Kind,
}

/// What's in a folder that Tabby can use: its folders, then the files it
/// opens or imports, each by name (case aside). Hidden ones are left out.
pub fn list_dir(dir: &Path) -> Result<Vec<Entry>> {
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
                .unwrap_or(false);
            let kind = if is_dir { Kind::Unknown } else { kind(&path) };
            if !is_dir && kind == Kind::Unknown {
                return None;
            }
            Some(Entry {
                path,
                name,
                dir: is_dir,
                kind,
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

/// Whether `name` holds every word of `query` (case aside).
pub fn matches(name: &str, query: &str) -> bool {
    let n = name.to_lowercase();
    query
        .split_whitespace()
        .all(|w| n.contains(&w.to_lowercase()))
}

/// Looks through every folder below `root` for what Tabby reads (and
/// folders) whose names hold every word of `query`, nearest first;
/// `found` gets them a folder at a time and returns false to stop.
pub fn search(root: &Path, query: &str, found: &mut dyn FnMut(Vec<Entry>) -> bool) {
    use std::collections::{HashSet, VecDeque};
    if query.trim().is_empty() {
        return;
    }
    let mut queue = VecDeque::from([root.to_path_buf()]);
    // Symlinked folders can loop.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    while let Some(dir) = queue.pop_front() {
        if !seen.insert(std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone())) {
            continue;
        }
        let Ok(entries) = list_dir(&dir) else {
            continue;
        };
        let mut hits = Vec::new();
        for e in entries {
            if e.dir {
                queue.push_back(e.path.clone());
            }
            if matches(&e.name, query) {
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
    }
}
