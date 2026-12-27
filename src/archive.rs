//! Take the .vpk files out of a downloaded archive.
//!
//! 7-Zip runs as a separate program. If a bad archive makes it crash, the app
//! only sees a failed command.

use crate::desktop::clean_env;
use crate::vpk::{VpkIndex, read_index};
use crate::{Result, err, io_reason};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

const ARCHIVES: [&str; 7] = ["zip", "rar", "7z", "tar", "gz", "xz", "bz2"];
const MAX_UNPACKED: u64 = 12 * 1024 * 1024 * 1024;

/// One mod file as the game sees it: a _dir.vpk and its numbered parts.
#[derive(Debug, Clone)]
pub struct VpkSet {
    /// Path inside the archive, for the user to read.
    pub name: String,
    pub main: PathBuf,
    /// "_000" to the file.
    pub parts: BTreeMap<String, PathBuf>,
    pub index: Arc<VpkIndex>,
}

impl VpkSet {
    pub fn size(&self) -> u64 {
        std::iter::once(&self.main).chain(self.parts.values()).filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum()
    }

    pub fn shares_files_with(&self, other: &Self) -> bool {
        self.index.game_files().any(|f| other.index.files.contains(f))
    }
}

fn seven_zip() -> Result<PathBuf> {
    let near = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("7zzs")));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/bin/7zzs");
    [near, Some(source)].into_iter().flatten().find(|p| p.is_file()).map_or_else(
        || {
            let paths = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&paths)
                .flat_map(|d| ["7zz", "7zzs", "7z"].map(|n| d.join(n)))
                .find(|p| p.is_file())
                .ok_or_else(|| err!("7-Zip was not found."))
        },
        Ok,
    )
}

/// Run 7-Zip. Exit codes 0 and 1 (warning) are fine.
fn run(args: &[&std::ffi::OsStr]) -> Result<(bool, String)> {
    let mut cmd = Command::new(seven_zip()?);
    clean_env(&mut cmd);
    // "-p-" gives a wrong password, so 7-Zip never waits for one.
    let out = cmd
        .args(args)
        .args(["-p-", "-bd", "-y"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| err!("7-Zip could not start: {}.", io_reason(&e)))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    Ok((matches!(out.status.code(), Some(0 | 1)), text))
}

fn failure(text: &str, other: &str) -> crate::Error {
    let low = text.to_lowercase();
    if low.contains("password") || low.contains("encrypted") {
        err!("The archive needs a password. Install this mod by hand.")
    } else {
        err!("{other}")
    }
}

fn unpack(archive: &Path, out: &Path, patterns: &[String]) -> Result<()> {
    fs::create_dir_all(out).map_err(|e| err!("The mod could not be unpacked: {}.", io_reason(&e)))?;
    let (ok, text) = run(&["l".as_ref(), "-slt".as_ref(), "--".as_ref(), archive.as_os_str()])?;
    if !ok {
        return Err(failure(&text, "The archive is damaged, or its type is not supported."));
    }
    let listed = text.split_once("----------").map_or("", |p| p.1);
    let total: u64 = listed.lines().filter_map(|l| l.strip_prefix("Size = ")?.trim().parse::<u64>().ok()).fold(0, u64::saturating_add);
    if total > MAX_UNPACKED {
        return Err(err!("The archive is too large to unpack safely."));
    }
    let mut target = std::ffi::OsString::from("-o");
    target.push(out);
    let mut args: Vec<&std::ffi::OsStr> = vec!["x".as_ref(), &target];
    args.extend(patterns.iter().map(|p| p.as_ref() as &std::ffi::OsStr));
    args.extend(["--".as_ref(), archive.as_os_str()]);
    let (ok, text) = run(&args)?;
    if !ok {
        let full = text.to_lowercase().contains("no space left");
        let why = if full { "The disk is full, so the mod could not be unpacked." } else { "The archive could not be unpacked. The download may be damaged." };
        return Err(failure(&text, why));
    }
    Ok(())
}

/// Files that are really inside root. Links are skipped.
fn regular_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 24 => walk(&e.path(), depth + 1, out),
                Ok(t) if t.is_file() => out.push(e.path()),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out.sort();
    out
}

/// "pak01_000" gives ("pak01", "_000").
pub fn split_part(stem: &str) -> Option<(&str, &str)> {
    let (head, tail) = stem.split_at_checked(stem.len().checked_sub(4)?)?;
    (tail.starts_with('_') && tail[1..].bytes().all(|b| b.is_ascii_digit())).then_some((head, tail))
}

/// Pair each main VPK with its numbered parts.
pub fn group_vpks(paths: &[PathBuf], root: &Path) -> Vec<VpkSet> {
    let is_vpk = |p: &&PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk"));
    let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut all: Vec<&PathBuf> = paths.iter().filter(is_vpk).collect();
    all.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    let name = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned();
    let mut used: Vec<&PathBuf> = Vec::new();
    let mut out = Vec::new();
    for main in &all {
        let low = stem(main);
        let Some(base) = low.strip_suffix("_dir") else { continue };
        let mut parts = BTreeMap::new();
        for p in &all {
            if p.parent() == main.parent()
                && let Some((head, tail)) = split_part(&stem(p))
                    && head == base {
                        parts.insert(tail.to_owned(), (*p).clone());
                        used.push(p);
                    }
        }
        used.push(main);
        out.push(VpkSet { name: name(main), main: (*main).clone(), parts, index: Arc::default() });
    }
    for p in all {
        if !used.contains(&p) {
            out.push(VpkSet { name: name(p), main: p.clone(), parts: BTreeMap::new(), index: Arc::default() });
        }
    }
    out
}

/// Unpack an archive and return the valid VPK files in it.
pub fn extract_vpks(archive: &Path, name: &str, workdir: &Path) -> Result<Vec<VpkSet>> {
    let out = workdir.join("files");
    let failed = |e: std::io::Error| err!("The mod could not be unpacked: {}.", io_reason(&e));
    fs::create_dir_all(&out).map_err(failed)?;
    let ext = |p: &Path| p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if ext(Path::new(name)) == "vpk" {
        let file = Path::new(name).file_name().unwrap_or("mod.vpk".as_ref());
        fs::copy(archive, out.join(file)).map_err(failed)?;
    } else {
        let mut wanted = vec!["-ir!*.vpk".to_owned()];
        wanted.extend(ARCHIVES.map(|e| format!("-ir!*.{e}")));
        unpack(archive, &out, &wanted)?;
        // Some authors put one archive inside another.
        for inner in regular_files(&out).into_iter().filter(|p| ARCHIVES.contains(&ext(p).as_str())).take(20) {
            let folder = inner.with_file_name(format!("{} ", inner.file_stem().unwrap_or_default().to_string_lossy()).trim_end());
            let folder = if folder.exists() { inner.with_extension("unpacked") } else { folder };
            if let Err(e) = unpack(&inner, &folder, &wanted[..1]) {
                log::info!("{}: {e}", inner.display());
            }
        }
    }

    let mut good = Vec::new();
    let mut problem = None;
    for mut set in group_vpks(&regular_files(&out), &out) {
        match read_index(&set.main) {
            Err(e) => problem = problem.or(Some(e.0)),
            Ok(i) if !i.parts.iter().all(|n| set.parts.contains_key(&format!("_{n:03}"))) => {
                problem = problem.or(Some("A numbered part of the VPK is missing.".into()));
            }
            Ok(i) => {
                set.index = Arc::new(i);
                good.push(set);
            }
        }
    }
    match (good.is_empty(), problem) {
        (false, _) => Ok(good),
        (true, Some(p)) => Err(err!("The mod file cannot be used. {p}")),
        (true, None) => Err(err!("This download has no .vpk file, so the app cannot install it. Read the mod page for the steps.")),
    }
}

/// Pick files that do not replace each other. Variants of one skin overlap.
pub fn default_choice(sets: &[VpkSet]) -> Vec<usize> {
    let mut chosen: Vec<usize> = Vec::new();
    for (i, s) in sets.iter().enumerate() {
        if chosen.iter().all(|j| !s.shares_files_with(&sets[*j])) {
            chosen.push(i);
        }
    }
    chosen
}
