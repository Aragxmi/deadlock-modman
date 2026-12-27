//! Deadbolt, a small Deadlock mod manager for Linux.

pub mod archive;
pub mod config;
pub mod desktop;
pub mod gamebanana;
pub mod gameinfo;
pub mod index;
pub mod library;
pub mod logger;
pub mod richtext;
pub mod service;
pub mod share;
pub mod single;
pub mod steam;
pub mod ui;
pub mod vpk;

pub const APP_NAME: &str = "Deadbolt";
pub const APP_ID: &str = "deadbolt";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEADLOCK_APPID: &str = "1422450";

/// An error with a message that is ready for the user to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Make an [`Error`] with `format!` syntax.
#[macro_export]
macro_rules! err {
    ($($arg:tt)*) => { $crate::Error(format!($($arg)*)) };
}

/// Describe a file error in plain words.
pub fn io_reason(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        PermissionDenied => "this user has no permission".into(),
        NotFound => "the file or folder does not exist".into(),
        StorageFull | QuotaExceeded => "the disk is full".into(),
        ReadOnlyFilesystem => "the disk is read-only".into(),
        _ => {
            let text = e.to_string();
            text.split(" (os error").next().unwrap_or(&text).to_lowercase()
        }
    }
}
