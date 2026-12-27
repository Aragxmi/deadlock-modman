//! A list of mods to share: a text file with links, or a short code.
//!
//! The code holds the same facts as the text, without the names. It needs no server,
//! so it never expires. Its form is `DEADBOLT1-` and then base64 of:
//! a count, then for each mod a page id with two flags, a file id, and a 16-bit
//! checksum for each installed file name. The last three bytes are a checksum of the rest.

use crate::archive::VpkSet;
use crate::gamebanana::{Model, ModFile, PageId, parse_link};
use crate::library::Mod;
use crate::{APP_NAME, Result, VERSION, err};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt::Write;

const PREFIX: &str = "DEADBOLT1-";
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
}

impl Entry {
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
    let wanted = mods.iter().filter(|m| m.enabled || !only_on);
    let mut left_out = 0;
    let list = wanted
        .filter_map(|m| {
            let Some(page) = m.page() else {
                left_out += 1;
                return None;
            };
            let parts = m.paks.iter().map(|p| Part::Name(p.name.clone())).collect();
            Some(Entry { page, file: m.file_id, on: m.enabled, name: m.name.clone(), parts })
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
        for p in &e.parts {
            if let Part::Name(n) = p {
                let _ = writeln!(out, "  use: {}", plain(n));
            }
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
    }
    let check = Sha256::digest(&raw);
    raw.extend(&check[..3]);
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(raw))
}

fn from_code(code: &str) -> Option<Vec<Entry>> {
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
        let model = if head & 2 > 0 { Model::Sound } else { Model::Mod };
        list.push(Entry { page: PageId { model, id: head >> 2 }, file, on: head & 1 > 0, name: String::new(), parts: sums });
    }
    Some(list)
}

/// A chat app can break a long code into lines, and other words can follow it.
/// The checksum shows where the code ends.
fn find_code(text: &str) -> Option<Vec<Entry>> {
    let mut code = String::new();
    for word in text.split_whitespace().take(60) {
        let part = word.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').next()?;
        code += part;
        if let Some(list) = from_code(&code) {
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
    if list.is_empty()
        && let Some(at) = text.to_ascii_uppercase().find(PREFIX) {
            list = find_code(&text[at + PREFIX.len()..]).ok_or_else(|| err!("This code is damaged or not complete. Copy it again."))?;
        }
    let mut seen = HashSet::new();
    list.retain(|e| e.page.id > 0 && seen.insert((e.page, e.file)));
    match list.len() {
        0 => Err(err!("This text has no code and no GameBanana link.")),
        n if n > MOST => Err(err!("This list has {n} mods. The app can import {MOST} at once.")),
        _ => Ok(list),
    }
}

fn from_text(text: &str) -> Vec<Entry> {
    let mut list: Vec<Entry> = Vec::new();
    for line in text.lines().map(str::trim) {
        let links: Vec<PageId> = line
            .split(|c: char| c.is_whitespace() || "<>()[]{}\"'|,".contains(c))
            .filter_map(|word| parse_link(word.trim_end_matches(['.', ';', ':', '!', '*'])))
            .map(|l| l.0)
            .collect();
        let field = line.split_once(':').map(|(k, v)| (k.to_ascii_lowercase(), v.trim()));
        match (field, list.last_mut()) {
            // Fields come first: the name of a mod can have a link in it.
            (Some((key, value)), Some(e)) if ["name", "file", "use", "state"].contains(&key.as_str()) => match key.as_str() {
                "name" => value.clone_into(&mut e.name),
                "file" => e.file = value.parse().unwrap_or(0),
                "use" => e.parts.push(Part::Name(value.into())),
                _ => e.on = !value.eq_ignore_ascii_case("off"),
            },
            _ => list.extend(links.into_iter().map(|page| Entry { page, file: 0, on: true, name: String::new(), parts: Vec::new() })),
        }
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
            Entry { page: page(650_634), file: 1_900_001, on: true, name: "QOL Lock: [x] https://gamebanana.com/mods/1".into(), parts: names(&["Blue version/pak11_dir.vpk", "Main/pak10_dir.vpk"]) },
            Entry { page: PageId { model: Model::Sound, id: 97_470 }, file: 0, on: false, name: "Звук".into(), parts: Vec::new() },
            Entry { page: page(691_863), file: 1_851_504, on: true, name: "Yamato".into(), parts: names(&["pak20_dir.vpk"]) },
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
