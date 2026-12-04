//! The `tole-desktop-rune` binary: the Rune window on a live local serve, or the
//! reason it cannot open. See the library for what it does.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use tole_desktop::cli::{self, Command};

fn main() -> ExitCode {
    match cli::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{}", tole_rune_app::text::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("{}", tole_rune_app::text::version());
            ExitCode::SUCCESS
        }
        Ok(Command::Run) => run(),
        Err(why) => {
            eprintln!("tole-desktop-rune: {why}\n{}", tole_rune_app::text::USAGE);
            ExitCode::from(2)
        }
    }
}

#[cfg(unix)]
fn run() -> ExitCode {
    use tole_desktop::app::Boot;

    let boot = match Boot::from_env() {
        Ok(boot) => boot,
        Err(err) => {
            eprintln!("tole-desktop-rune: {err}");
            return ExitCode::FAILURE;
        }
    };
    match tole_rune_app::run::run_shell(boot) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("tole-desktop-rune: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(unix))]
fn run() -> ExitCode {
    eprintln!("tole-desktop-rune: the live window needs macOS or Linux");
    ExitCode::FAILURE
}
