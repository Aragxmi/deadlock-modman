//! A list of mods to share: a text file with links, or a short code.
//!
//! The code holds the same facts as the text, without the names. It needs no server,
//! so it never expires. Its form is `DEADBOLT1-` and then base64 of:
//! a count, then for each mod a page id with two flags, a file id, and a 16-bit
//! checksum for each installed file name. The last three bytes are a checksum of the rest.
//!
//! `DEADBOLT2-` has two more numbers for each mod: the place of its main mod in the list
//! (0 for none), and which of its files are off. A list without these uses the first form,
//! so that older versions of the app can read it.

use crate::archive::VpkSet;
use crate::gamebanana::{Model, ModFile, PageId, parse_link};
use crate::library::{Mod, is_on};
use crate::{APP_NAME, Result, VERSION, err};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt::Write;

const PREFIX: &str = "DEADBOLT1-";
const PREFIX_GROUPS: &str = "DEADBOLT2-";
/// More than any real list. A wrong or hostile text cannot start endless downloads.
const MOST: usize = 300;

/// Which file inside of a download was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Name(String),
    Sum(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub page: PageId,
    /// 0 if the list does not say which file.
    pub file: u64,
    pub on: bool,
    /// Empty if the list has only a link.
    pub name: String,
    pub parts: Vec<Part>,
    /// The place of the main mod in the list, if this is an add-on.
    pub main: Option<usize>,
    /// For each part: is it off?
    pub off: Vec<bool>,
}

impl Entry {
    /// Which files of the installed mod the list turns off. Empty if the list does not say it.
    pub fn switched_off(&self, m: &Mod) -> Vec<bool> {
        if self.parts.is_empty() {
            return Vec::new();
        }
        let off = |name: &str| {
            let at = self.parts.iter().position(|p| match p {
                Part::Name(n) => n.eq_ignore_ascii_case(name),
                Part::Sum(n) => *n == sum(name),
            });
            at.and_then(|i| self.off.get(i)).is_some_and(|off| *off)
        };
        m.paks.iter().map(|p| off(&p.name)).collect()
    }

    /// Find the same files in the download. None if they are not all there.
    pub fn choose(&self, sets: &[VpkSet]) -> Option<Vec<usize>> {
        if self.parts.is_empty() {
            return None;
        }
        let find = |p: &Part| sets.iter().position(|s| match p {
            Part::Name(n) => s.name.eq_ignore_ascii_case(n),
            Part::Sum(n) => sum(&s.name) == *n,
        });
        let mut out = self.parts.iter().map(find).collect::<Option<Vec<_>>>()?;
        out.sort_unstable();
        out.dedup();
        Some(out)
    }
}

impl Entry {
    /// Is this the installed mod? A list with only a link accepts each file of the page.
    pub fn is(&self, m: &Mod) -> bool {
        m.page() == Some(self.page) && (self.file == 0 || self.file == m.file_id)
    }

    /// The file to download. If the page does not have it any more, take the only current one.
    pub fn find(&self, files: &[ModFile]) -> Result<ModFile> {
        if let Some(f) = files.iter().find(|f| f.id == self.file) {
            return Ok(f.clone());
        }
        let mut current = files.iter().filter(|f| !f.archived);
        match (current.next(), current.next()) {
            (Some(f), None) => Ok(f.clone()),
            (None, _) => Err(err!("The page has no file to download.")),
            _ if self.file == 0 => Err(err!("The page has more than one file. Choose one on the page.")),
            _ => Err(err!("The file from the list is not on the page any more. Choose one of the current files.")),
        }
    }
}

fn sum(name: &str) -> u16 {
    let d = Sha256::digest(name.to_lowercase());
    u16::from_be_bytes([d[0], d[1]])
}

/// The mods that a list can hold, and the number of mods without a page.
pub fn entries(mods: &[Mod], only_on: bool) -> (Vec<Entry>, usize) {
    let wanted: Vec<&Mod> = mods.iter().filter(|m| !only_on || is_on(mods, m)).collect();
    let mut left_out = 0;
    let listed: Vec<&str> = wanted.iter().filter(|m| m.page().is_some()).map(|m| m.id.as_str()).collect();
    let list = wanted
        .iter()
        .filter_map(|m| {
            let Some(page) = m.page() else {
                left_out += 1;
                return None;
            };
            let parts = m.paks.iter().map(|p| Part::Name(p.name.clone())).collect();
            let main = listed.iter().position(|id| *id == m.parent);
            let off = m.paks.iter().map(|p| p.off).collect();
            Some(Entry { page, file: m.file_id, on: m.enabled, name: m.name.clone(), parts, main, off })
        })
        .collect();
    (list, left_out)
}

/// One line without line breaks, so that a name cannot look like a field.
fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn to_text(list: &[Entry]) -> String {
    let mut out = format!(
        "Deadlock mod list, made with {APP_NAME} {VERSION}\n\n\
         To install these mods, open {APP_NAME}, click Import, and choose this file.\n\
         You can also open each link. The first mod wins if two mods change the same file.\n"
    );
    for e in list {
        let _ = write!(out, "\n{}\n  name: {}\n", e.page.url(), plain(&e.name));
        if e.file > 0 {
            let _ = writeln!(out, "  file: {}", e.file);
        }
        for (i, p) in e.parts.iter().enumerate() {
            if let Part::Name(n) = p {
                let off = e.off.get(i).is_some_and(|off| *off);
                let _ = writeln!(out, "  {}: {}", if off { "use, but off" } else { "use" }, plain(n));
            }
        }
        if let Some(main) = e.main.and_then(|i| list.get(i)) {
            let _ = writeln!(out, "  add-on of: {}", if main.file > 0 { format!("file {}", main.file) } else { main.page.url() });
        }
        if !e.on {
            out.push_str("  state: off\n");
        }
    }
    out
}

fn put(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn take(raw: &mut &[u8]) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..63).step_by(7) {
        let (first, rest) = raw.split_first()?;
        *raw = rest;
        n |= u64::from(first & 0x7F) << shift;
        if first & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

pub fn to_code(list: &[Entry]) -> String {
    let groups = list.iter().any(|e| e.main.is_some() || e.off.contains(&true));
    let mut raw = Vec::new();
    put(&mut raw, list.len() as u64);
    for e in list {
        put(&mut raw, e.page.id << 2 | u64::from(e.page.model == Model::Sound) << 1 | u64::from(e.on));
        put(&mut raw, e.file);
        put(&mut raw, e.parts.len() as u64);
        for p in &e.parts {
            raw.extend(match p {
                Part::Name(n) => sum(n),
                Part::Sum(n) => *n,
            }.to_be_bytes());
        }
        if groups {
            put(&mut raw, e.main.map_or(0, |i| i as u64 + 1));
            put(&mut raw, e.off.iter().take(60).enumerate().filter(|(_, off)| **off).map(|(i, _)| 1u64 << i).sum());
        }
    }
    let check = Sha256::digest(&raw);
    raw.extend(&check[..3]);
    format!("{}{}", if groups { PREFIX_GROUPS } else { PREFIX }, URL_SAFE_NO_PAD.encode(raw))
}

fn from_code(code: &str, groups: bool) -> Option<Vec<Entry>> {
    let raw = URL_SAFE_NO_PAD.decode(code).ok()?;
    let (mut raw, check) = raw.split_at_checked(raw.len().checked_sub(3)?)?;
    if Sha256::digest(raw)[..3] != *check {
        return None;
    }
    let raw = &mut raw;
    let count = take(raw)?;
    let mut list = Vec::new();
    for _ in 0..count {
        let (head, file, parts) = (take(raw)?, take(raw)?, take(raw)?);
        let mut sums = Vec::new();
        for _ in 0..parts {
            let (sum, rest) = raw.split_first_chunk::<2>()?;
            sums.push(Part::Sum(u16::from_be_bytes(*sum)));
            *raw = rest;
        }
        let (mut main, mut off) = (None, vec![false; sums.len()]);
        if groups {
            main = usize::try_from(take(raw)?).ok()?.checked_sub(1);
            let bits = take(raw)?;
            off.iter_mut().enumerate().take(60).for_each(|(i, off)| *off = bits >> i & 1 > 0);
        }
        let model = if head & 2 > 0 { Model::Sound } else { Model::Mod };
        list.push(Entry { page: PageId { model, id: head >> 2 }, file, on: head & 1 > 0, name: String::new(), parts: sums, main, off });
    }
    Some(list)
}

/// A chat app can break a long code into lines, and other words can follow it.
/// The checksum shows where the code ends.
fn find_code(text: &str, groups: bool) -> Option<Vec<Entry>> {
    let mut code = String::new();
    for word in text.split_whitespace().take(60) {
        let part = word.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').next()?;
        code += part;
        if let Some(list) = from_code(&code, groups) {
            return Some(list);
        }
        if part.len() < word.len() {
            break;
        }
    }
    None
}

/// Read a code, a saved list, or any text with GameBanana links.
pub fn read(text: &str) -> Result<Vec<Entry>> {
    let mut list = from_text(text);
    let upper = text.to_ascii_uppercase();
    let start = |(prefix, groups): (&str, bool)| upper.find(prefix).map(|at| (at + prefix.len(), groups));
    if list.is_empty()
        && let Some((at, groups)) = [(PREFIX, false), (PREFIX_GROUPS, true)].into_iter().find_map(start)
    {
        list = find_code(&text[at..], groups).ok_or_else(|| err!("This code is damaged or not complete. Copy it again."))?;
    }
    // Remove what is there twice, and keep the numbers of the main mods right.
    let mut seen = HashSet::new();
    let keep: Vec<bool> = list.iter().map(|e| e.page.id > 0 && seen.insert((e.page, e.file))).collect();
    let place = |i: usize| keep.get(i).copied().unwrap_or(false).then(|| keep[..i].iter().filter(|k| **k).count());
    list.iter_mut().for_each(|e| e.main = e.main.and_then(place));
    let mut kept = keep.iter();
    list.retain(|_| kept.next() == Some(&true));
    match list.len() {
        0 => Err(err!("This text has no code and no GameBanana link.")),
        n if n > MOST => Err(err!("This list has {n} mods. The app can import {MOST} at once.")),
        _ => Ok(list),
    }
}

fn from_text(text: &str) -> Vec<Entry> {
    let mut list: Vec<Entry> = Vec::new();
    let mut mains: Vec<(usize, String)> = Vec::new();
    for line in text.lines().map(str::trim) {
        let links: Vec<PageId> = line
            .split(|c: char| c.is_whitespace() || "<>()[]{}\"'|,".contains(c))
            .filter_map(|word| parse_link(word.trim_end_matches(['.', ';', ':', '!', '*'])))
            .map(|l| l.0)
            .collect();
        let field = line.split_once(':').map(|(k, v)| (k.to_ascii_lowercase(), v.trim()));
        let count = list.len();
        match (field, list.last_mut()) {
            // Fields come first: the name of a mod can have a link in it.
            (Some((key, value)), Some(e)) if ["name", "file", "use", "use, but off", "add-on of", "state"].contains(&key.as_str()) => match key.as_str() {
                "name" => value.clone_into(&mut e.name),
                "file" => e.file = value.parse().unwrap_or(0),
                "use" | "use, but off" => {
                    e.parts.push(Part::Name(value.into()));
                    e.off.push(key != "use");
                }
                "add-on of" => mains.push((count - 1, value.to_owned())),
                _ => e.on = !value.eq_ignore_ascii_case("off"),
            },
            _ => list.extend(links.into_iter().map(|page| Entry { page, file: 0, on: true, name: String::new(), parts: Vec::new(), main: None, off: Vec::new() })),
        }
    }
    for (at, value) in mains {
        let file = value.to_ascii_lowercase().strip_prefix("file ").and_then(|n| n.trim().parse::<u64>().ok()).filter(|n| *n > 0);
        let page = parse_link(&value).map(|l| l.0);
        list[at].main = list.iter().position(|e| file.is_some_and(|f| f == e.file) || page == Some(e.page)).filter(|i| *i != at);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Entry> {
        let page = |id| PageId { model: Model::Mod, id };
        let names = |n: &[&str]| n.iter().map(|n| Part::Name((*n).into())).collect::<Vec<_>>();
        vec![
            Entry { page: page(650_634), file: 1_900_001, on: true, name: "QOL Lock: [x] https://gamebanana.com/mods/1".into(), parts: names(&["Blue version/pak11_dir.vpk", "Main/pak10_dir.vpk"]), main: None, off: vec![false; 2] },
            Entry { page: PageId { model: Model::Sound, id: 97_470 }, file: 0, on: false, name: "Звук".into(), parts: Vec::new(), main: None, off: Vec::new() },
            Entry { page: page(691_863), file: 1_851_504, on: true, name: "Yamato".into(), parts: names(&["pak20_dir.vpk"]), main: None, off: vec![false] },
        ]
    }

    #[test]
    fn text_and_code_give_the_same_list() {
        let list = sample();
        assert_eq!(read(&to_text(&list)).unwrap(), list);
        assert_eq!(read(&to_text(&list).replace('\n', "\r\n")).unwrap(), list);
        let code = to_code(&list);
        assert!(code.len() < 70, "{code}");
        assert!(read(&format!("{code} have fun")).is_ok());
        let got = read(&format!("my mods: `{}\n{}` have fun", &code[..30], &code[30..])).unwrap();
        for (a, b) in got.iter().zip(&list) {
            assert_eq!((a.page, a.file, a.on, a.parts.len()), (b.page, b.file, b.on, b.parts.len()));
        }
        assert_eq!(got[0].parts[0], Part::Sum(sum("blue VERSION/pak11_dir.vpk")));
    }

    #[test]
    fn groups_stay_together() {
        let mut list = sample();
        assert!(to_code(&list).starts_with(PREFIX));
        list[0].off[1] = true;
        list[1].main = Some(0);
        list[2].main = Some(0);
        assert_eq!(read(&to_text(&list)).unwrap(), list);
        let code = to_code(&list);
        assert!(code.starts_with(PREFIX_GROUPS));
        let got = read(&code).unwrap();
        for (a, b) in got.iter().zip(&list) {
            assert_eq!((a.main, &a.off), (b.main, &b.off));
        }
        // The same mod two times: the numbers still point to the right main mod.
        let twice = [list[2].clone(), list[2].clone(), Entry { main: None, ..list[0].clone() }, Entry { main: Some(2), ..list[1].clone() }];
        assert_eq!(read(&to_code(&twice)).unwrap().iter().map(|e| e.main).collect::<Vec<_>>(), [Some(0), None, Some(1)]);
        // A number outside of the list is ignored.
        list[2].main = Some(77);
        assert_eq!(read(&to_code(&list)).unwrap()[2].main, None);
    }

    #[test]
    fn plain_links_work() {
        let list = read("try <https://gamebanana.com/mods/5>, [this](https://gamebanana.com/sounds/7) and gamebanana.com/mods/5.").unwrap();
        assert_eq!(list.iter().map(|e| (e.page.id, e.on)).collect::<Vec<_>>(), [(5, true), (7, true)]);
    }

    #[test]
    fn damaged_codes_are_refused_and_never_panic() {
        let code = to_code(&sample());
        for i in 0..code.len() {
            assert!(read(&code[..i]).is_err());
            let mut other = code.clone().into_bytes();
            other[i] = if other[i] == b'A' { b'B' } else { b'A' };
            assert!(read(&String::from_utf8(other).unwrap()).is_err(), "{i}");
        }
        for raw in [&[0xFF; 40][..], &[0xFF, 0xFF, 0x7F], &[]] {
            let mut raw = raw.to_vec();
            let check = Sha256::digest(&raw);
            raw.extend(&check[..3]);
            assert!(read(&format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(raw))).is_err());
        }
        assert!(read("DEADBOLT1-é").is_err() && read("").is_err());
    }
}
