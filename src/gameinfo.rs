//! Read and repair the SearchPaths block of Deadlock's gameinfo.gi.
//!
//! The block that mods need, in this order:
//!
//! ```text
//! Game                citadel/addons
//! Mod                 citadel
//! Write               citadel
//! Game                citadel
//! Write               core
//! Mod                 core
//! Game                core
//! ```
//!
//! Only these seven lines are managed. Comments, language paths and any new
//! paths that Valve adds stay where they are. The code works on bytes, so the
//! text encoding and the line endings of the file do not change.

use crate::{Result, config, err, io_reason};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const ADDONS: &str = "citadel/addons";
const CITADEL_LINES: [(&str, &str); 3] = [("Mod", "citadel"), ("Write", "citadel"), ("Game", "citadel")];
const CORE_LINES: [(&str, &str); 3] = [("Write", "core"), ("Mod", "core"), ("Game", "core")];
const KEEP_BACKUPS: usize = 15;
const MAX_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Open,
    Close,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    text: String,
    start: usize,
    end: usize,
}

/// One "key value" line in SearchPaths.
#[derive(Debug, Clone)]
pub struct Entry {
    pub key: String,
    pub value: String,
    start: usize,
    end: usize,
}

impl Entry {
    fn pair(&self) -> (String, String) {
        let value = self.value.replace('\\', "/").to_lowercase();
        let value = value.trim_end_matches('/');
        (self.key.to_lowercase(), value.strip_prefix("./").unwrap_or(value).to_owned())
    }

    fn is(&self, key: &str, value: &str) -> bool {
        let (k, v) = self.pair();
        k == key && v == value
    }

    fn managed(&self) -> bool {
        let (k, v) = self.pair();
        matches!(k.as_str(), "game" | "mod" | "write") && matches!(v.as_str(), ADDONS | "citadel" | "core")
    }
}

/// What [`update_file`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    AlreadyRight,
    Updated,
}

fn tokenize(text: &[u8]) -> Result<Vec<Token>> {
    let mut out = Vec::new();
    let mut i = if text.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    let word = |a: usize, b: usize| String::from_utf8_lossy(&text[a..b]).into_owned();
    while i < text.len() {
        match text[i] {
            c if c.is_ascii_whitespace() || c == 0x0B => i += 1,
            b'/' if text.get(i + 1) == Some(&b'/') => {
                while i < text.len() && !matches!(text[i], b'\r' | b'\n') {
                    i += 1;
                }
            }
            c @ (b'{' | b'}') => {
                let kind = if c == b'{' { Kind::Open } else { Kind::Close };
                out.push(Token { kind, text: String::new(), start: i, end: i + 1 });
                i += 1;
            }
            b'"' => {
                let mut j = i + 1;
                while j < text.len() && text[j] != b'"' {
                    j += if text[j] == b'\\' && matches!(text.get(j + 1), Some(b'"' | b'\\')) { 2 } else { 1 };
                }
                if j >= text.len() {
                    return Err(err!("gameinfo.gi has a quote that is never closed."));
                }
                out.push(Token { kind: Kind::Text, text: word(i + 1, j), start: i, end: j + 1 });
                i = j + 1;
            }
            _ => {
                let start = i;
                while i < text.len() && !text[i].is_ascii_whitespace() && !matches!(text[i], b'"' | b'{' | b'}') {
                    i += 1;
                }
                out.push(Token { kind: Kind::Text, text: word(start, i), start, end: i });
            }
        }
    }
    Ok(out)
}

/// Every value that a key has in a Valve text file, at any depth.
pub fn values_of(text: &[u8], key: &str) -> Vec<String> {
    let Ok(tokens) = tokenize(text) else { return Vec::new() };
    tokens
        .windows(2)
        .filter(|w| w[0].kind == Kind::Text && w[1].kind == Kind::Text && w[0].text.eq_ignore_ascii_case(key))
        .map(|w| w[1].text.replace("\\\\", "\\"))
        .collect()
}

/// Returns where the inside of the SearchPaths braces starts, and the entries.
fn find_search_paths(text: &[u8]) -> Result<(usize, Vec<Entry>)> {
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<Token> = None;
    let mut current: Option<(usize, Vec<Entry>)> = None;
    let mut found: Option<(usize, Vec<Entry>)> = None;

    for tok in tokenize(text)? {
        match tok.kind {
            Kind::Open => {
                let name = pending.take().ok_or_else(|| err!("gameinfo.gi has a block without a name."))?;
                stack.push(name.text.to_lowercase());
                if found.is_none() && current.is_none() && stack == ["gameinfo", "filesystem", "searchpaths"] {
                    current = Some((tok.end, Vec::new()));
                }
            }
            Kind::Close => {
                if stack.len() == 3 && current.is_some() {
                    found = current.take();
                }
                if stack.pop().is_none() {
                    return Err(err!("gameinfo.gi has one closing brace too many."));
                }
                pending = None;
            }
            Kind::Text => match pending.take() {
                None => pending = Some(tok),
                // A platform condition such as [$WIN32] belongs to the pair before it.
                Some(key) if key.text.starts_with("[$") && key.text.ends_with(']') => pending = Some(tok),
                Some(key) => {
                    if let (3, Some((_, entries))) = (stack.len(), current.as_mut()) {
                        entries.push(Entry { key: key.text, value: tok.text, start: key.start, end: tok.end });
                    }
                }
            },
        }
    }
    if !stack.is_empty() {
        return Err(err!("gameinfo.gi has a block that is never closed."));
    }
    found.ok_or_else(|| err!("gameinfo.gi has no SearchPaths block."))
}

pub fn read_entries(text: &[u8]) -> Result<Vec<Entry>> {
    Ok(find_search_paths(text)?.1)
}

/// True if the managed lines are right, so the file needs no edit.
pub fn is_correct(text: &[u8], mods_on: bool) -> Result<bool> {
    let entries = read_entries(text)?;
    if !mods_on {
        return Ok(!entries.iter().any(|e| e.is("game", ADDONS)));
    }
    let managed: Vec<_> = entries.iter().filter(|e| e.managed()).map(Entry::pair).collect();
    let wanted: Vec<_> = std::iter::once(("Game", ADDONS))
        .chain(CITADEL_LINES)
        .chain(CORE_LINES)
        .map(|(k, v)| (k.to_lowercase(), v.to_owned()))
        .collect();
    let first_game = entries.iter().find(|e| e.key.eq_ignore_ascii_case("game"));
    Ok(managed == wanted && first_game.is_some_and(|e| e.is("game", ADDONS)))
}

/// Widen a span to its full line if nothing else is on that line.
fn line_span(text: &[u8], start: usize, end: usize) -> (usize, usize, bool) {
    let eol = |c: &u8| matches!(c, b'\r' | b'\n');
    let from = text[..start].iter().rposition(&eol).map_or(0, |i| i + 1);
    let mut to = text[end..].iter().position(eol).map_or(text.len(), |i| end + i);
    let after = text[end..to].trim_ascii();
    if !text[from..start].trim_ascii().is_empty() || !(after.is_empty() || after.starts_with(b"//")) {
        return (start, end, false);
    }
    to += if text[to..].starts_with(b"\r\n") { 2 } else { usize::from(to < text.len()) };
    (from, to, true)
}

/// Return the text with the managed lines replaced by the right ones.
pub fn patch(text: &[u8], mods_on: bool) -> Result<Vec<u8>> {
    if is_correct(text, mods_on)? {
        return Ok(text.to_vec());
    }
    let (block_start, entries) = find_search_paths(text)?;
    let span = |e: &Entry| line_span(text, e.start, e.end);
    let at = |e: &Entry| span(e).0;
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();

    if mods_on {
        let newline = if text.windows(2).any(|w| w == b"\r\n") { "\r\n" } else { "\n" };
        let indent = indent_of(text, &entries, block_start);
        let render = |pairs: &[(&str, &str)]| -> Vec<u8> {
            pairs.iter().flat_map(|(k, v)| [&indent[..], format!("{k:<20}{v}{newline}").as_bytes()].concat()).collect()
        };
        let managed: Vec<&Entry> = entries.iter().filter(|e| e.managed()).collect();
        edits.extend(managed.iter().map(|e| (span(e).0, span(e).1, Vec::new())));

        // Each group goes where its old lines were.
        let find = |key: &str, value: &str| managed.iter().find(|e| e.is(key, value)).map(|e| at(e));
        let citadel_at = find("game", "citadel")
            .or_else(|| managed.iter().find(|e| e.pair().1 != "core").map(|e| at(e)))
            .or_else(|| managed.first().map(|e| at(e)))
            .unwrap_or_else(|| after_language_lines(text, &entries, block_start));
        let core_at = find("game", "core").map_or(citadel_at, |p| p.max(citadel_at));
        // The addons line must come before every other Game line.
        let foreign = entries.iter().find(|e| !e.managed() && e.key.eq_ignore_ascii_case("game")).map(at);
        let addons_at = foreign.map_or(citadel_at, |p| p.min(citadel_at));

        edits.push((addons_at, addons_at, render(&[("Game", ADDONS)])));
        edits.push((citadel_at, citadel_at, render(&CITADEL_LINES)));
        edits.push((core_at, core_at, render(&CORE_LINES)));
    } else {
        edits.extend(entries.iter().filter(|e| e.is("game", ADDONS)).map(|e| (span(e).0, span(e).1, Vec::new())));
    }

    // Inserts at a position go before a removal that starts there. The sort is stable,
    // so inserts at the same position keep the order above.
    edits.sort_by_key(|(a, b, _)| (*a, *b));
    let mut out = Vec::with_capacity(text.len() + 400);
    let mut pos = 0;
    for (a, b, body) in edits {
        let a = a.max(pos);
        out.extend_from_slice(&text[pos..a]);
        out.extend_from_slice(&body);
        pos = pos.max(b);
    }
    out.extend_from_slice(&text[pos..]);

    // Refuse to write anything that does not read back correctly.
    if !is_correct(&out, mods_on)? {
        return Err(err!("The SearchPaths block has an unusual layout, so the file was not changed."));
    }
    let others = |t: &[u8]| -> Result<Vec<(String, String)>> {
        Ok(read_entries(t)?.into_iter().filter(|e| !e.managed()).map(|e| (e.key, e.value)).collect())
    };
    if others(text)? != others(&out)? {
        return Err(err!("The edit would change other search paths, so the file was not changed."));
    }
    Ok(out)
}

fn indent_of(text: &[u8], entries: &[Entry], block_start: usize) -> Vec<u8> {
    for e in entries.iter().filter(|e| e.managed()).chain(entries) {
        let (from, _, whole) = line_span(text, e.start, e.end);
        if whole {
            return text[from..e.start].to_vec();
        }
    }
    let from = text[..block_start].iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
    let mut indent: Vec<u8> = text[from..].iter().copied().take_while(|c| matches!(c, b' ' | b'\t')).collect();
    indent.push(b'\t');
    indent
}

fn after_language_lines(text: &[u8], entries: &[Entry], block_start: usize) -> usize {
    if let Some(e) = entries.iter().rev().find(|e| e.key.to_lowercase().starts_with("game_")) {
        return line_span(text, e.start, e.end).1;
    }
    let rest = &text[block_start..];
    match rest.iter().position(|c| *c == b'\n') {
        Some(i) if rest[..i].trim_ascii().is_empty() => block_start + i + 1,
        _ => block_start,
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    match fs::metadata(path) {
        Ok(m) if m.len() > MAX_SIZE => return Err(err!("gameinfo.gi is too large to be the real file.")),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(err!("There is no gameinfo.gi in {}.", path.parent().unwrap_or(path).display()));
        }
        Err(e) => return Err(err!("gameinfo.gi could not be read: {}.", io_reason(&e))),
    }
    fs::read(path).map_err(|e| err!("gameinfo.gi could not be read: {}.", io_reason(&e)))
}

pub fn check_file(path: &Path, mods_on: bool) -> Result<bool> {
    is_correct(&read(path)?, mods_on)
}

/// Write the right lines into gameinfo.gi. Safe to run at any time.
pub fn update_file(path: &Path, backups: &Path, mods_on: bool) -> Result<Outcome> {
    let old = read(path)?;
    let new = patch(&old, mods_on)?;
    if new == old {
        return Ok(Outcome::AlreadyRight);
    }
    backup(&old, backups).map_err(|e| err!("The backup of gameinfo.gi could not be saved: {}.", io_reason(&e)))?;
    let write = || -> std::io::Result<()> {
        let real = fs::canonicalize(path)?;
        let mode = fs::metadata(&real)?.permissions();
        config::write_atomic(&real, &new, Some(mode))
    };
    write().map_err(|e| err!("gameinfo.gi could not be written: {}.", io_reason(&e)))?;
    Ok(Outcome::Updated)
}

fn backup(raw: &[u8], dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let digest: String = Sha256::digest(raw).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let mut old: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("gameinfo-") && n.ends_with(".gi")))
        .collect();
    if old.iter().any(|p| p.to_string_lossy().ends_with(&format!("-{digest}.gi"))) {
        return Ok(());
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    config::write_atomic(&dir.join(format!("gameinfo-{stamp}-{digest}.gi")), raw, None)?;
    old.sort();
    let extra = (old.len() + 1).saturating_sub(KEEP_BACKUPS);
    for p in &old[..extra] {
        let _ = fs::remove_file(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const SAMPLE: &str = include_str!("../tests/fixtures/gameinfo_sample.gi");
    const MANAGED: &str = "\t\t\tGame                citadel/addons\r\n\t\t\tMod                 citadel\r\n\t\t\tWrite               citadel\r\n\t\t\tGame                citadel\r\n\t\t\tWrite               core\r\n\t\t\tMod                 core\r\n\t\t\tGame                core\r\n";

    fn with(body: &str) -> String {
        assert!(SAMPLE.contains(MANAGED));
        SAMPLE.replace(MANAGED, &body.replace('\n', "\r\n"))
    }

    fn fixed(text: &str) -> String {
        String::from_utf8(patch(text.as_bytes(), true).unwrap()).unwrap()
    }

    #[test]
    fn right_file_does_not_change() {
        assert!(is_correct(SAMPLE.as_bytes(), true).unwrap());
        assert_eq!(fixed(SAMPLE), SAMPLE);
    }

    #[test]
    fn every_broken_form_becomes_the_exact_lines() {
        for body in [
            "\t\t\tGame\t\t\t\tcitadel\n\t\t\tGame\t\t\t\tcore\n",
            "\t\t\tMod                 citadel\n\t\t\tWrite               citadel\n\t\t\tGame                citadel\n\t\t\tWrite               core\n\t\t\tMod                 core\n\t\t\tGame                core\n",
            "\t\t\tGame                citadel\n\t\t\tGame                citadel/addons\n\t\t\tGame                core\n",
            "\t\t\tGame citadel/addons\n\t\t\tGame citadel/addons\n\t\t\tGame citadel\n\t\t\tGame core\n",
            "\t\t\tgame                Citadel\\Addons\n\t\t\tGAME                citadel\n\t\t\tGame                core\n",
            "\t\t\t\"Game\"\t\"citadel\"\n\t\t\t\"Game\"\t\"core\"\n",
            "\t\t\tGame                core\n\t\t\tMod                 core\n\t\t\tGame                citadel\n\t\t\tWrite               citadel\n",
            "\t\t\tMod                 core\n\t\t\tGame                citadel\n",
            "",
            "\t\t\tGame                citadel // main\n\t\t\tGame                core\n",
        ] {
            let broken = with(body);
            assert!(!is_correct(broken.as_bytes(), true).unwrap(), "{body}");
            assert_eq!(fixed(&broken), SAMPLE, "{body}");
        }
    }

    #[test]
    fn comments_and_new_paths_survive() {
        let t = fixed(&with("\t\t\t// Game citadel/addons\n\t\t\tGame citadel_base\n\t\t\tGame citadel\n\t\t\tGame citadel_shared\n\t\t\tGame core\n\t\t\tAddonRoot citadel_addons\n"));
        assert!(t.contains("// Game citadel/addons"));
        let got: Vec<String> = read_entries(t.as_bytes()).unwrap().iter().filter(|e| !e.key.starts_with("Game_")).map(|e| format!("{} {}", e.key, e.value)).collect();
        assert_eq!(got, ["Game citadel/addons", "Game citadel_base", "Mod citadel", "Write citadel", "Game citadel", "Game citadel_shared", "Write core", "Mod core", "Game core", "AddonRoot citadel_addons"]);
    }

    #[test]
    fn condition_after_a_value_is_not_a_key() {
        let t = with("\t\t\tGame citadel [$WIN32]\n\t\t\tGame core\n");
        // The condition shares the line, so the edit must still give a correct file.
        assert!(is_correct(fixed(&t).as_bytes(), true).unwrap());
    }

    #[test]
    fn off_removes_only_the_addons_line() {
        let off = patch(SAMPLE.as_bytes(), false).unwrap();
        assert_eq!(off, SAMPLE.replace("\t\t\tGame                citadel/addons\r\n", "").as_bytes());
        assert_eq!(patch(&off, false).unwrap(), off);
        assert_eq!(patch(&off, true).unwrap(), SAMPLE.as_bytes());
    }

    #[test]
    fn unix_endings_and_other_encodings_stay() {
        let t = with("\t\t\tGame citadel\n\t\t\tGame core\n").replace("\r\n", "\n").replace('\t', "  ");
        let f = fixed(&t);
        assert!(!f.contains('\r') && f.contains("\n      Game                citadel/addons\n"));
        let mut latin = t.into_bytes();
        latin.extend_from_slice(b"// caf\xe9\n");
        assert!(patch(&latin, true).unwrap().ends_with(b"// caf\xe9\n"));
    }

    #[test]
    fn damaged_files_are_refused_and_never_panic() {
        for bad in ["", "hello", "\"GameInfo\"\n{\n", "\"GameInfo\" { FileSystem { } }", "}", "{", "\"", &SAMPLE[..900]] {
            assert!(patch(bad.as_bytes(), true).is_err(), "{bad}");
        }
        // Cut the file at every byte, and flip bytes. Nothing may panic or give a wrong file.
        let raw = with("\t\t\tGame citadel\n\t\t\tGame core\n").into_bytes();
        for i in 0..raw.len() {
            let _ = patch(&raw[..i], true);
            for c in [b'{', b'}', b'"', b'\n', 0xFF] {
                let mut t = raw.clone();
                t[i] = c;
                if let Ok(new) = patch(&t, true) {
                    assert!(is_correct(&new, true).unwrap());
                }
            }
        }
    }

    #[test]
    fn write_keeps_mode_and_link_and_makes_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let (real, link, backups) = (dir.path().join("real.gi"), dir.path().join("gameinfo.gi"), dir.path().join("b"));
        let stock = with("\t\t\tGame citadel\n\t\t\tGame core\n");
        fs::write(&real, &stock).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o444)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(update_file(&link, &backups, true).unwrap(), Outcome::Updated);
        assert_eq!(fs::read_to_string(&real).unwrap(), SAMPLE);
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o444);
        assert_eq!(update_file(&link, &backups, true).unwrap(), Outcome::AlreadyRight);
        let saved: Vec<_> = fs::read_dir(&backups).unwrap().flatten().collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(fs::read_to_string(saved[0].path()).unwrap(), stock);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }
}
