//! The fonts text can use: which families this computer has, and loading
//! one face of a family. Only the few header tables that say what a font is
//! called are read to list them, so hundreds of fonts take moments.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ab_glyph::{FontVec, VariableFont};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A font family by name. The name is kept once for the whole run, so a
/// style stays a plain value that can be copied around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontFamily(&'static str);

impl FontFamily {
    /// The app's own choice: Arial or its closest free twin.
    pub const DEFAULT: Self = Self("");
    /// The other four are kinds rather than names, so a preset looks right on
    /// every system: each takes the first font of its kind that is there.
    pub const SERIF: Self = Self("serif");
    pub const MONO: Self = Self("monospace");
    pub const HANDWRITTEN: Self = Self("cursive");
    pub const HEADLINE: Self = Self("headline");

    pub const GENERIC: [Self; 5] =
        [Self::DEFAULT, Self::SERIF, Self::MONO, Self::HANDWRITTEN, Self::HEADLINE];

    pub fn named(name: &str) -> Self {
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut names = NAMES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(known) = names.get(name) {
            return Self(known);
        }
        let kept: &'static str = Box::leak(name.to_string().into_boxed_str());
        names.insert(kept);
        Self(kept)
    }

    /// The name as saved; empty for the default.
    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DEFAULT => "Default",
            Self::SERIF => "Serif",
            Self::MONO => "Mono",
            Self::HANDWRITTEN => "Handwritten",
            Self::HEADLINE => "Headline",
            Self(name) => name,
        }
    }

    /// Families to try for this one, best first.
    fn candidates(self) -> &'static [&'static str] {
        match self {
            Self::SERIF => &["Georgia", "Times New Roman", "Liberation Serif", "Noto Serif", "DejaVu Serif"],
            Self::MONO => &["Courier New", "Menlo", "Consolas", "Liberation Mono", "DejaVu Sans Mono", "Droid Sans Mono"],
            Self::HANDWRITTEN => &[
                "Bradley Hand", "Segoe Print", "Ink Free", "Comic Sans MS", "Dancing Script", "Caveat",
                "Comic Neue", "Z003", "Comfortaa",
            ],
            Self::HEADLINE => &[
                "Impact", "Anton", "Bebas Neue", "Oswald", "Montserrat", "Arial Black", "Roboto Condensed",
                "Nimbus Sans Narrow", "Liberation Sans Narrow",
            ],
            // Only asked for when the usual files of the default are missing.
            Self::DEFAULT => &["Noto Sans", "Roboto", "Adwaita Sans", "Cantarell", "Inter", "Ubuntu", "Open Sans"],
            _ => &[],
        }
    }
}

impl Serialize for FontFamily {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for FontFamily {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|name| Self::named(&name))
    }
}

/// Every family to offer: the generic ones, then the system's by name. The
/// first call reads the font folders, so make it off the UI thread.
pub fn font_families() -> &'static [FontFamily] {
    static FAMILIES: OnceLock<Vec<FontFamily>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut names: Vec<&str> = system_fonts().iter().map(|font| font.family.as_str()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        // Loading ignores case, so these would be the same font twice.
        names.dedup_by_key(|name| name.to_lowercase());
        FontFamily::GENERIC.into_iter().chain(names.into_iter().map(FontFamily::named)).collect()
    })
}

/// One face, and which of the wanted traits it really has.
pub(crate) struct Face {
    pub font: FontVec,
    pub bold: bool,
    pub italic: bool,
}

/// The face of a family closest to what is wanted, or `None` when the
/// family isn't on this computer.
pub(crate) fn load(family: FontFamily, bold: bool, italic: bool) -> Option<Face> {
    let fonts = system_fonts();
    let of = |name: &str| fonts.iter().filter(|font| font.family.eq_ignore_ascii_case(name)).collect::<Vec<_>>();
    if !FontFamily::GENERIC.contains(&family) {
        return best(&of(family.0), bold, italic);
    }
    family
        .candidates()
        .iter()
        .find_map(|name| best(&of(name), bold, italic))
        .or_else(|| {
            // The default must always find something to write with.
            (family == FontFamily::DEFAULT)
                .then(|| fonts.iter().find_map(|font| best(&[font], bold, italic)))
                .flatten()
        })
}

fn best(fonts: &[&SystemFont], bold: bool, italic: bool) -> Option<Face> {
    let target: u16 = if bold { 700 } else { 400 };
    let mut fonts = fonts.to_vec();
    fonts.sort_by_key(|font| {
        (font.italic != italic, font.width.abs_diff(5), font.weight.abs_diff(target))
    });
    fonts.into_iter().find_map(|file| {
        let data = std::fs::read(&file.path).ok()?;
        let mut font = FontVec::try_from_vec_and_index(data, file.index).ok()?;
        // A variable font holds every weight in one file.
        let varied = font.set_variation(b"wght", target as f32);
        Some(Face { font, bold: file.weight >= 600 || (varied && bold), italic: file.italic })
    })
}

#[derive(Debug)]
struct SystemFont {
    path: PathBuf,
    /// Which font of a collection file.
    index: u32,
    family: String,
    weight: u16,
    /// 1 (condensed) to 9 (expanded); 5 is normal.
    width: u16,
    italic: bool,
}

fn system_fonts() -> &'static [SystemFont] {
    static FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut found = Vec::new();
        for folder in font_folders() {
            scan(&folder, 0, &mut found);
        }
        // Folders list in any order; the same machine must always pick the
        // same file.
        found.sort_by(|a, b| a.path.cmp(&b.path).then(a.index.cmp(&b.index)));
        found
    })
}

fn font_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/run/host/fonts",
        "/system/fonts",
        "/System/Library/Fonts",
        "/Library/Fonts",
        "C:\\Windows\\Fonts",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        folders.extend([".fonts", ".local/share/fonts", "Library/Fonts"].map(|sub| home.join(sub)));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        folders.push(local.join("Microsoft\\Windows\\Fonts"));
    }
    folders
}

fn scan(folder: &Path, depth: usize, found: &mut Vec<SystemFont>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            // A link back up would go round forever.
            if depth < 6 {
                scan(&path, depth + 1, found);
            }
            continue;
        }
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if matches!(extension.as_str(), "ttf" | "otf" | "ttc" | "otc") {
            let _ = read_file(&path, found);
        }
    }
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = vec![0; length];
    file.read_exact(&mut data).ok()?;
    Some(data)
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn read_file(path: &Path, found: &mut Vec<SystemFont>) -> Option<()> {
    let mut file = File::open(path).ok()?;
    let head = read_at(&mut file, 0, 12)?;
    let offsets = if &head[..4] == b"ttcf" {
        let count = u32_at(&head, 8)?.min(64) as usize;
        let list = read_at(&mut file, 12, count * 4)?;
        (0..count).filter_map(|index| u32_at(&list, index * 4)).collect()
    } else {
        vec![0]
    };
    for (index, offset) in offsets.into_iter().enumerate() {
        if let Some(font) = read_font(&mut file, offset as u64, path, index as u32) {
            found.push(font);
        }
    }
    Some(())
}

fn read_font(file: &mut File, offset: u64, path: &Path, index: u32) -> Option<SystemFont> {
    let count = u16_at(&read_at(file, offset + 4, 2)?, 0)? as usize;
    let tables = read_at(file, offset + 12, count * 16)?;
    let find = |tag: &[u8; 4]| {
        let record = tables.chunks_exact(16).find(|record| &record[..4] == tag)?;
        Some((u32_at(record, 8)? as u64, u32_at(record, 12)? as usize))
    };
    // Without outlines (color emoji, bitmaps) there is nothing to draw.
    find(b"glyf").or_else(|| find(b"CFF ")).or_else(|| find(b"CFF2"))?;
    let (at, length) = find(b"name")?;
    let family = family_name(&read_at(file, at, length.min(1 << 20))?)?;
    // A leading dot marks fonts a system keeps for itself.
    if family.starts_with('.') {
        return None;
    }
    let (at, length) = find(b"OS/2")?;
    let os2 = read_at(file, at, length.min(96))?;
    // Fonts that say which scripts they cover, but not Latin, are for other
    // alphabets or symbols.
    let ranges = os2.get(42..58)?;
    if ranges.iter().any(|&byte| byte != 0) && u32_at(ranges, 0)? & 1 == 0 {
        return None;
    }
    Some(SystemFont {
        path: path.to_path_buf(),
        index,
        family,
        weight: u16_at(&os2, 4)?,
        width: u16_at(&os2, 6)?,
        italic: u16_at(&os2, 62)? & 0x201 != 0,
    })
}

/// The family in a font's name table: the one meant for menus when there is
/// one (all weights under one name), in English when there is a choice.
fn family_name(table: &[u8]) -> Option<String> {
    let count = u16_at(table, 2)? as usize;
    let strings = u16_at(table, 4)? as usize;
    let mut best: Option<(u8, String)> = None;
    for record in table.get(6..)?.chunks_exact(12).take(count) {
        let field = |index: usize| u16_at(record, index * 2);
        let (platform, language, id) = (field(0)?, field(2)?, field(3)?);
        let rank = match (id, platform, language) {
            (16, 3, 0x409) => 5,
            (16, _, _) => 4,
            (1, 3, 0x409) => 3,
            (1, 0 | 3, _) => 2,
            (1, _, _) => 1,
            _ => continue,
        };
        if best.as_ref().is_some_and(|(found, _)| *found >= rank) {
            continue;
        }
        let start = strings + field(5)? as usize;
        let Some(bytes) = table.get(start..start + field(4)? as usize) else { continue };
        let name = if platform == 1 {
            bytes.iter().map(|&byte| byte as char).collect()
        } else {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
            String::from_utf16_lossy(&units)
        };
        if !name.trim().is_empty() {
            best = Some((rank, name.trim().to_string()));
        }
    }
    best.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_listed_once_and_load() {
        let families = font_families();
        assert_eq!(families[..5], FontFamily::GENERIC);
        let mut names: Vec<_> = families.iter().map(|family| family.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), families.len());
        if let Some(font) = system_fonts().first() {
            assert!(load(FontFamily::named(&font.family), true, false).is_some());
            assert!(load(FontFamily::DEFAULT, false, false).is_some());
        }
        assert!(load(FontFamily::named("No Such Font 123"), false, false).is_none());
    }

    #[test]
    fn a_name_saves_as_plain_text() {
        let family = FontFamily::named("Open Sans");
        let json = serde_json::to_string(&family).unwrap();
        assert_eq!(json, "\"Open Sans\"");
        assert_eq!(serde_json::from_str::<FontFamily>(&json).unwrap(), family);
    }
}
