//! Only one copy of the app runs. A second start gives its link to the first.

use crate::APP_ID;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

fn socket() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        Some(dir) if dir.is_dir() => dir.join(format!("{APP_ID}.sock")),
        _ => {
            let uid = std::fs::metadata("/proc/self").map_or(0, |m| m.uid());
            std::env::temp_dir().join(format!("{APP_ID}-{uid}.sock"))
        }
    }
}

pub enum Start {
    /// This is the only copy. Links from later starts arrive at the listener.
    First(Option<UnixListener>),
    /// Another copy took the link.
    HandedOver,
}

pub fn start(link: &str) -> Start {
    let path = socket();
    // Two starts at the same moment must not both think that they are the first.
    let gate = std::fs::File::create(path.with_extension("lock"));
    if let Ok(gate) = &gate {
        let _ = rustix::fs::flock(gate, rustix::fs::FlockOperation::LockExclusive);
    }
    if let Ok(mut s) = UnixStream::connect(&path) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
        let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
        // Wait for the answer, because the first copy may still open its window.
        // A copy that hangs must not block the new one forever.
        if writeln!(s, "{}", link.replace('\n', " ")).is_ok() && matches!(s.read(&mut [0; 2]), Ok(1..)) {
            return Start::HandedOver;
        }
    }
    let _ = std::fs::remove_file(&path);
    Start::First(UnixListener::bind(&path).map_err(|e| log::warn!("{}: {e}", path.display())).ok())
}

/// Call `receive` with the link of each later start. An empty text means "show the window".
pub fn listen(listener: UnixListener, receive: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let mut line = String::new();
            if BufReader::new((&stream).take(4096)).read_line(&mut line).is_ok() {
                let _ = (&stream).write_all(b"ok");
                receive(line.trim().to_owned());
            }
        }
    });
}
