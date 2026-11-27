//! Which files Tabby opens, which it imports, and what it saves as.
//!
//! Tab files (Guitar Pro, MusicXML) are *opened*: they are edited and can
//! be saved back. MIDI files and chiptunes are *imported*: their notes
//! become tab in a new, unsaved document, since there is no writing changes
//! back into a game's music.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use tablature::doc::{self, Document};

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
    let data = std::fs::read(path).map_err(|e| anyhow!("can't read {}: {e}", path.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut d = doc::read(&name, &data).map_err(|e| anyhow!("{name}: {e}"))?;
    if d.info.title.trim().is_empty() {
        d.info.title = stem(path);
    }
    Ok(d)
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
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = doc::write(d, &name).map_err(|e| anyhow!("{e}"))?;
    // Written beside it first, so a failure leaves the old file whole.
    let tmp = path.with_extension(format!("{}.part", doc::extension(&name)));
    std::fs::write(&tmp, &bytes).map_err(|e| anyhow!("can't write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| anyhow!("can't write {}: {e}", path.display()))?;
    Ok(())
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
