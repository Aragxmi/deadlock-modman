use deadbolt::config::{Settings, backup_dir};
use deadbolt::gameinfo::{self, Outcome};
use deadbolt::library::{Library, is_on};
use deadbolt::{APP_NAME, VERSION, steam, ui};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "Manage Deadlock mods.

Usage: deadbolt [LINK]

  LINK        a GameBanana link to open
  --fix       write the mod lines into gameinfo.gi, then stop
  --list      print the installed mods, then stop
  --version   print the version
  --help      print this text";

fn game(settings: &Settings) -> Option<PathBuf> {
    let game = Some(settings.game_dir.clone()).filter(|p| steam::is_game_dir(p)).or_else(steam::find_game);
    if game.is_none() {
        eprintln!("{APP_NAME}: Deadlock was not found.");
    }
    game
}

/// This runs before each game start, so it does nothing that is not needed.
fn fix() -> ExitCode {
    let settings = Settings::load();
    let Some(game) = game(&settings) else { return ExitCode::FAILURE };
    match gameinfo::update_file(&game.join("gameinfo.gi"), &backup_dir(), settings.mods_on) {
        Ok(Outcome::Updated) => println!("{APP_NAME}: gameinfo.gi is updated."),
        Ok(Outcome::AlreadyRight) => println!("{APP_NAME}: gameinfo.gi already has the right lines."),
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn list() -> ExitCode {
    let Some(game) = game(&Settings::load()) else { return ExitCode::FAILURE };
    let mods = Library::open(&game).mods;
    for m in &mods {
        let slot = m.slots().next().filter(|_| is_on(&mods, m)).map_or("--".into(), |s| format!("{s:02}"));
        println!("{}", [slot.as_str(), &m.name, &m.version, &m.author, &m.url].join("  ").trim_end());
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        Some("--fix") => fix(),
        Some("--list") => list(),
        Some("--version" | "-V") => {
            println!("{APP_NAME} {VERSION}");
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        Some(a) if a.starts_with('-') => {
            eprintln!("{APP_NAME}: unknown option {a}\n\n{HELP}");
            ExitCode::FAILURE
        }
        link => ui::run(link.unwrap_or_default()),
    }
}
