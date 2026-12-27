//! Read the file list of a Valve VPK. Nothing here changes a VPK.

use crate::{Result, err, io_reason};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const SIGNATURE: u32 = 0x55AA_1234;
const MAX_TREE: u64 = 256 * 1024 * 1024;
const IN_THIS_FILE: u16 = 0x7FFF;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct VpkIndex {
    pub files: HashSet<Box<str>>,
    /// Numbers of the _000.vpk parts that it needs.
    pub parts: BTreeSet<u16>,
}

impl VpkIndex {
    /// Files that can replace game files. Notes in the top folder do not count.
    pub fn game_files(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| &**f).filter(|f| f.contains('/'))
    }
}

struct Tree<'a>(&'a [u8]);

impl<'a> Tree<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n).ok_or_else(|| err!("The VPK file list is damaged."))?;
        self.0 = rest;
        Ok(head)
    }

    fn text(&mut self) -> Result<String> {
        let end = self.0.iter().position(|b| *b == 0).ok_or_else(|| err!("The VPK file list is damaged."))?;
        let text = String::from_utf8_lossy(&self.0[..end]).into_owned();
        self.0 = &self.0[end + 1..];
        Ok(text)
    }

    fn u16(&mut self) -> Result<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
}

pub fn read_index(path: &Path) -> Result<VpkIndex> {
    let fail = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => err!("The VPK is cut short."),
        _ => err!("The VPK could not be read: {}.", io_reason(&e)),
    };
    let mut f = File::open(path).map_err(fail)?;
    let length = f.metadata().map_err(fail)?.len();
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(fail)?;
    let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    if word(0) != SIGNATURE {
        return Err(err!("The file is not a VPK."));
    }
    match word(4) {
        1 => {}
        2 => f.read_exact(&mut [0u8; 16]).map_err(fail)?,
        v => return Err(err!("VPK version {v} is not supported.")),
    }
    // Check the size before the read, so that a bad header cannot ask for a lot of memory.
    let size = u64::from(word(8));
    if size > MAX_TREE || size > length {
        return Err(err!("The VPK is cut short."));
    }
    let mut tree = vec![0u8; size as usize];
    f.read_exact(&mut tree).map_err(fail)?;
    parse(&tree)
}

fn parse(raw: &[u8]) -> Result<VpkIndex> {
    let mut tree = Tree(raw);
    let mut out = VpkIndex::default();
    loop {
        let ext = tree.text()?;
        if ext.is_empty() {
            return Ok(out);
        }
        loop {
            let folder = tree.text()?;
            if folder.is_empty() {
                break;
            }
            loop {
                let name = tree.text()?;
                if name.is_empty() {
                    break;
                }
                tree.take(4)?; // checksum
                let preload = tree.u16()?;
                let part = tree.u16()?;
                tree.take(10)?; // offset, length, end mark
                tree.take(preload.into())?;
                if part != IN_THIS_FILE {
                    out.parts.insert(part);
                }
                let mut full = if folder.trim().is_empty() { name } else { format!("{folder}/{name}") };
                if ext != " " {
                    full = format!("{full}.{ext}");
                }
                out.files.insert(full.to_lowercase().into_boxed_str());
            }
        }
    }
}

/// Valve's internal hero names that differ from the public names.
const HEROES: [(&str, &str); 21] = [
    ("atlas", "Abrams"), ("gigawatt", "Seven"), ("hornet", "Vindicta"), ("inferno", "Infernus"), ("ghost", "Lady Geist"),
    ("orion", "Grey Talon"), ("chrono", "Paradox"), ("synth", "Pocket"), ("engineer", "McGinnis"), ("digger", "Mo & Krill"),
    ("krill", "Mo & Krill"), ("tengu", "Ivy"), ("astro", "Holliday"), ("magician", "Sinclair"), ("nano", "Calico"),
    ("viper", "Vyper"), ("vampirebat", "Mina"), ("bookworm", "Paige"), ("frank", "Victor"), ("punkgoat", "Billy"), ("sumo", "Dynamo"),
];
const PLAIN: [(&str, &str); 28] = [
    ("abrams", "Abrams"), ("bebop", "Bebop"), ("calico", "Calico"), ("drifter", "Drifter"), ("doorman", "Doorman"),
    ("dynamo", "Dynamo"), ("haze", "Haze"), ("holliday", "Holliday"), ("infernus", "Infernus"), ("ivy", "Ivy"),
    ("kelvin", "Kelvin"), ("lash", "Lash"), ("mcginnis", "McGinnis"), ("mina", "Mina"), ("mirage", "Mirage"),
    ("paige", "Paige"), ("paradox", "Paradox"), ("pocket", "Pocket"), ("seven", "Seven"), ("shiv", "Shiv"),
    ("sinclair", "Sinclair"), ("victor", "Victor"), ("vindicta", "Vindicta"), ("viscous", "Viscous"), ("vyper", "Vyper"),
    ("warden", "Warden"), ("wraith", "Wraith"), ("yamato", "Yamato"),
];
const KINDS: [(&str, &str); 8] = [
    ("panorama/", "HUD"), ("sounds/", "sounds"), ("soundevents/", "sounds"), ("particles/", "effects"),
    ("maps/", "maps"), ("models/", "models"), ("materials/", "textures"), ("scripts/", "scripts"),
];

/// A short guess at what a VPK changes, for mods with no metadata.
pub fn describe(index: &VpkIndex) -> String {
    let mut heroes: HashMap<&str, usize> = HashMap::new();
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for name in &index.files {
        if let Some((_, kind)) = KINDS.iter().find(|(p, _)| name.starts_with(p)) {
            *kinds.entry(kind).or_default() += 1;
        }
        let about_heroes = name.contains("hero") || name.contains("sounds/") || name.contains("vo/");
        let mut hit: Vec<&str> = Vec::new();
        for word in name.split(['/', '_', '.', '-']) {
            let plain = PLAIN.iter().find(|(k, _)| *k == word);
            let internal = HEROES.iter().find(|(k, _)| about_heroes && *k == word);
            if let Some((_, hero)) = plain.or(internal)
                && !hit.contains(hero) {
                    hit.push(hero);
                    *heroes.entry(hero).or_default() += 1;
                }
        }
    }
    let top = |m: HashMap<&'static str, usize>, n: usize| -> Vec<(&'static str, usize)> {
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.truncate(n);
        v
    };
    let heroes = top(heroes, 2);
    let best = heroes.first().map_or(0, |h| h.1);
    let heroes: Vec<_> = heroes.into_iter().filter(|h| h.1 * 10 >= best * 3).map(|h| h.0).collect();
    let kinds: Vec<_> = top(kinds, 3).into_iter().map(|k| k.0).collect();
    [heroes.join(" and "), kinds.join(", ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ")
}

/// Write small VPK files for the tests.
#[doc(hidden)]
pub fn write_for_tests(path: &Path, files: &[(&str, &[u8])], part: Option<u16>) {
    let (mut tree, mut data) = (Vec::new(), Vec::new());
    for (name, body) in files {
        let (folder, base) = name.rsplit_once('/').unwrap_or((" ", name));
        let (stem, ext) = base.rsplit_once('.').unwrap_or((base, " "));
        for text in [ext, folder, stem] {
            tree.extend_from_slice(text.as_bytes());
            tree.push(0);
        }
        tree.extend_from_slice(&[0; 6]);
        tree.extend_from_slice(&part.unwrap_or(IN_THIS_FILE).to_le_bytes());
        tree.extend_from_slice(&(data.len() as u32).to_le_bytes());
        tree.extend_from_slice(&(body.len() as u32).to_le_bytes());
        tree.extend_from_slice(&[0xFF, 0xFF, 0, 0]);
        data.extend_from_slice(body);
    }
    tree.push(0);
    let mut out = Vec::new();
    for n in [SIGNATURE, 2, tree.len() as u32, if part.is_some() { 0 } else { data.len() as u32 }, 0, 0, 0] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&tree);
    if let Some(n) = part {
        std::fs::write(path.to_string_lossy().replace("_dir.vpk", &format!("_{n:03}.vpk")), &data).unwrap();
    } else {
        out.extend_from_slice(&data);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, out).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_and_parts() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a_dir.vpk");
        write_for_tests(&p, &[("models/heroes_staging/hornet/x.vmdl_c", b"abc"), ("readme.txt", b"hi")], Some(3));
        let idx = read_index(&p).unwrap();
        assert!(idx.files.contains("models/heroes_staging/hornet/x.vmdl_c") && idx.files.contains("readme.txt"));
        assert_eq!(idx.parts, BTreeSet::from([3]));
        assert_eq!(idx.game_files().count(), 1);
        assert_eq!(describe(&idx), "Vindicta: models");
    }

    #[test]
    fn damaged_files_give_an_error_and_never_panic() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a_dir.vpk");
        write_for_tests(&p, &[("models/a.vmdl_c", b"abc"), ("sounds/b.vsnd_c", b"d")], None);
        let raw = std::fs::read(&p).unwrap();
        for i in 0..raw.len() {
            std::fs::write(&p, &raw[..i]).unwrap();
            let _ = read_index(&p);
            for v in [0u8, 0x7F, 0xFF] {
                let mut t = raw.clone();
                t[i] = v;
                std::fs::write(&p, &t).unwrap();
                let _ = read_index(&p);
            }
        }
        // A header that asks for 4 GB must not get it.
        let mut huge = raw.clone();
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&p, huge).unwrap();
        assert!(read_index(&p).is_err());
    }
}
