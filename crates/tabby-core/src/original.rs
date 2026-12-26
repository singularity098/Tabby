//! The game music a song was imported from, kept with it: the original
//! file (and any files it needs, such as a mini PSF's library) so the
//! tune can be heard as the game plays it, beside the tab.
//!
//! It travels inside the files Tabby saves: in compressed MusicXML (MXL)
//! as extra entries under `original/` in its zip, which MusicXML readers
//! ignore; in Guitar Pro 5 as a payload after the end of the file (a zip
//! of the same entries, its length, and the tag `TABBYOGM`), which Guitar
//! Pro never reads that far to see.

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, Result};

/// The tag closing a payload at the end of a Guitar Pro 5 file.
const MAGIC: &[u8; 8] = b"TABBYOGM";
/// Where the files go inside a zip (an MXL, or the GP5 payload).
const DIR: &str = "original/";
const INFO: &str = "original/tabby-original.json";

/// The original music of a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Original {
    /// Which tune of the file (an NSF holds several).
    pub sub: Option<u32>,
    /// Its files by name, the one to play first, then what it needs.
    pub files: Vec<(String, Arc<Vec<u8>>)>,
}

impl Original {
    /// The file played.
    pub fn name(&self) -> &str {
        self.files.first().map_or("", |f| f.0.as_str())
    }

    /// Reads the file at `path` (tune `sub`), and the libraries a PSF
    /// names beside it.
    pub fn from_file(path: &Path, sub: Option<u32>) -> Result<Original> {
        let data =
            std::fs::read(path).map_err(|e| anyhow!("can't read {}: {e}", path.display()))?;
        let name = file_name(path);
        let mut files = vec![(name, Arc::new(data))];
        let dir = path.parent().unwrap_or(Path::new("."));
        let mut k = 0;
        while k < files.len() && files.len() < 16 {
            for lib in psf_libs(&files[k].1) {
                if files.iter().any(|f| f.0.eq_ignore_ascii_case(&lib)) {
                    continue;
                }
                if let Some(p) = find_beside(dir, &lib) {
                    if let Ok(b) = std::fs::read(&p) {
                        files.push((file_name(&p), Arc::new(b)));
                    }
                }
            }
            k += 1;
        }
        Ok(Original { sub, files })
    }

    /// Whether the original of a file with this name can be played (a
    /// chiptune or module; a MIDI file, or a DOS one that is MIDI in other
    /// clothes (DMX MUS, XMIDI, HMP...), is the tab's own sound already).
    pub fn playable(name: &str) -> bool {
        #[cfg(feature = "import")]
        {
            !chippy_tab::is_midi(name)
        }
        #[cfg(not(feature = "import"))]
        {
            let ext = tablature::doc::extension(name);
            !matches!(ext.as_str(), "mid" | "midi" | "kar" | "rmi" | "smf")
        }
    }

    /// The files as zip entries in `w`.
    fn write_entries<W: Write + std::io::Seek>(&self, w: &mut zip::ZipWriter<W>) -> Result<()> {
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let info = serde_json::json!({
            "main": self.name(),
            "sub": self.sub,
            "files": self.files.iter().map(|f| f.0.clone()).collect::<Vec<_>>(),
        });
        w.start_file(INFO, opts)?;
        w.write_all(serde_json::to_string_pretty(&info)?.as_bytes())?;
        for (name, data) in &self.files {
            w.start_file(format!("{DIR}{name}"), opts)?;
            w.write_all(data)?;
        }
        Ok(())
    }

    /// The files, zipped.
    pub fn to_zip(&self) -> Result<Vec<u8>> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        self.write_entries(&mut w)?;
        Ok(w.finish()?.into_inner())
    }

    /// Finds the original in a zip (an MXL, or a GP5 payload).
    pub fn from_zip(bytes: &[u8]) -> Option<Original> {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
        let mut info = String::new();
        z.by_name(INFO).ok()?.read_to_string(&mut info).ok()?;
        let info: serde_json::Value = serde_json::from_str(&info).ok()?;
        let main = info.get("main")?.as_str()?.to_string();
        let sub = info.get("sub").and_then(|s| s.as_u64()).map(|s| s as u32);
        let names: Vec<String> = info
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_else(|| vec![main.clone()]);
        let mut files = Vec::new();
        for n in names {
            // Only plain names: nothing that could climb out of a folder.
            // (With a colon, Windows takes a name for another drive's.)
            if n.is_empty() || n.contains(['/', '\\', ':']) || n.starts_with('.') {
                continue;
            }
            let mut b = Vec::new();
            if z.by_name(&format!("{DIR}{n}"))
                .ok()?
                .read_to_end(&mut b)
                .is_ok()
            {
                files.push((n, Arc::new(b)));
            }
        }
        if files.first().map(|f| &f.0) != Some(&main) {
            return None;
        }
        Some(Original { sub, files })
    }

    /// Writes the files into a folder of their own (in the temporary
    /// folder) for the emulators to open; returns the one to play.
    pub fn unpack(&self) -> Result<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (n, d) in &self.files {
            // (All of it: two tunes of one game can start alike.)
            n.hash(&mut h);
            d.hash(&mut h);
        }
        let dir = std::env::temp_dir()
            .join("tabby-original")
            .join(format!("{:016x}", h.finish()));
        std::fs::create_dir_all(&dir)?;
        for (n, d) in &self.files {
            let p = dir.join(n);
            if std::fs::metadata(&p).map(|m| m.len()).ok() != Some(d.len() as u64) {
                std::fs::write(&p, d.as_slice())?;
            }
        }
        Ok(dir.join(self.name()))
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The `_lib`, `_lib2`... files a PSF's tags name.
fn psf_libs(data: &[u8]) -> Vec<String> {
    if data.len() < 16 || &data[..3] != b"PSF" {
        return Vec::new();
    }
    let Some(at) = data.windows(5).position(|w| w == b"[TAG]") else {
        return Vec::new();
    };
    String::from_utf8_lossy(&data[at + 5..])
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim().to_ascii_lowercase().starts_with("_lib"))
        .map(|(_, v)| v.trim().replace('\\', "/"))
        .filter_map(|v| v.rsplit('/').next().map(String::from))
        .filter(|v| !v.is_empty())
        .collect()
}

/// A file in `dir` named `name`, whatever its case.
fn find_beside(dir: &Path, name: &str) -> Option<PathBuf> {
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|e| e.path())
}

/// A Guitar Pro 5 file with the original after its end.
pub fn append_to_gp5(gp5: &mut Vec<u8>, o: &Original) -> Result<()> {
    let z = o.to_zip()?;
    gp5.extend_from_slice(&z);
    gp5.extend_from_slice(&(z.len() as u64).to_le_bytes());
    gp5.extend_from_slice(MAGIC);
    Ok(())
}

/// A Guitar Pro 5 file without anything after its end, and the original
/// found there.
pub fn split_gp5(data: &[u8]) -> (&[u8], Option<Original>) {
    let n = data.len();
    if n < 16 || &data[n - 8..] != MAGIC {
        return (data, None);
    }
    let len = u64::from_le_bytes(data[n - 16..n - 8].try_into().unwrap()) as usize;
    if len > n - 16 {
        return (data, None);
    }
    let start = n - 16 - len;
    (&data[..start], Original::from_zip(&data[start..n - 16]))
}

/// A compressed MusicXML file with the original added to its zip.
pub fn add_to_mxl(mxl: &[u8], o: &Original) -> Result<Vec<u8>> {
    let mut src = zip::ZipArchive::new(Cursor::new(mxl))?;
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let f = src.by_index_raw(i)?;
        if f.name().starts_with(DIR) {
            continue;
        }
        w.raw_copy_file(f)?;
    }
    o.write_entries(&mut w)?;
    Ok(w.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Original {
        Original {
            sub: Some(3),
            files: vec![
                ("tune.nsf".into(), Arc::new(b"NESM\x1a....".to_vec())),
                ("lib.psflib".into(), Arc::new(vec![7; 100])),
            ],
        }
    }

    #[test]
    fn rides_along_in_gp5_and_mxl() {
        let o = sample();
        let mut gp5 = b"FICHIER GUITAR PRO v5.00 and the rest".to_vec();
        let plain = gp5.clone();
        append_to_gp5(&mut gp5, &o).unwrap();
        let (body, back) = split_gp5(&gp5);
        assert_eq!(body, plain.as_slice());
        assert_eq!(back, Some(o.clone()));
        assert_eq!(split_gp5(&plain).1, None);

        // An MXL keeps its own entries.
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        w.start_file("score.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(b"<score-partwise/>").unwrap();
        let mxl = w.finish().unwrap().into_inner();
        let with = add_to_mxl(&mxl, &o).unwrap();
        assert_eq!(Original::from_zip(&with), Some(o.clone()));
        let mut z = zip::ZipArchive::new(Cursor::new(&with)).unwrap();
        let mut s = String::new();
        z.by_name("score.xml")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert_eq!(s, "<score-partwise/>");
        // Saved again: replaced, not doubled.
        let again = add_to_mxl(&with, &o).unwrap();
        assert_eq!(zip::ZipArchive::new(Cursor::new(&again)).unwrap().len(), 4);

        let p = o.unpack().unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), o.files[0].1.as_slice());
        // Files alike at the start (and as long) don't take each other's place.
        let long = |end: u8| {
            let mut data = vec![1u8; 9000];
            data.push(end);
            Original {
                sub: None,
                files: vec![("same.nsf".into(), Arc::new(data))],
            }
        };
        let (a, b) = (long(1).unpack().unwrap(), long(2).unpack().unwrap());
        assert_eq!(std::fs::read(a).unwrap().last(), Some(&1));
        assert_eq!(std::fs::read(b).unwrap().last(), Some(&2));
        assert!(Original::playable("a.nsf") && !Original::playable("a.mid"));
        #[cfg(feature = "import")]
        assert!(!Original::playable("D_E1M1.mus") && !Original::playable("a.xmi"));
    }

    #[test]
    fn finds_psf_libraries() {
        let mut d = b"PSF\x01".to_vec();
        d.extend([0u8; 12]);
        d.extend(b"[TAG]title=x\n_lib=Game.psflib\n_lib2=sub\\other.psflib\n");
        assert_eq!(psf_libs(&d), vec!["Game.psflib", "other.psflib"]);
    }
}
