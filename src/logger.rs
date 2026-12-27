//! A small log file in the cache folder. It starts again at each start of the app.

use crate::config::cache_dir;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

struct FileLog(Mutex<File>);

impl Log for FileLog {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= Level::Warn || (m.level() == Level::Info && m.target().starts_with("deadbolt"))
    }

    fn log(&self, r: &Record) {
        if self.enabled(r.metadata()) {
            let time = chrono::Local::now().format("%H:%M:%S");
            if let Ok(mut f) = self.0.lock() {
                let _ = writeln!(f, "{time} {} {}: {}", r.level(), r.target(), r.args());
            }
        }
    }

    fn flush(&self) {}
}

pub fn path() -> PathBuf {
    cache_dir().join("log.txt")
}

pub fn start() {
    let _ = std::fs::create_dir_all(cache_dir());
    if let Ok(file) = File::create(path())
        && log::set_boxed_logger(Box::new(FileLog(Mutex::new(file)))).is_ok() {
            log::set_max_level(LevelFilter::Info);
        }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        default(info);
    }));
}
