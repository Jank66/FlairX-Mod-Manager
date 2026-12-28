//! Builds and publishes releases:
//!
//! ```text
//! cargo xtask package [--target windows|linux] [--exe FILE]
//! cargo xtask publish [--notes FILE] [--ref BRANCH] [--dry-run]
//! ```
//!
//! `package` puts the archives into `dist/VERSION`; run it for both systems.
//! With `cargo-zigbuild` Windows makes the one for Linux, too, and Linux makes
//! one that also runs on older systems.
//! `--exe` packs a program that is built already. `publish` uploads them to
//! GitLab with the token in the environment variable `GITLAB_TOKEN`.

mod package;
mod publish;
mod zig;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flairx_core::update;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("in the workspace")
}

fn dist() -> PathBuf {
    root().join("dist").join(VERSION)
}

/// The arguments after the command: `--name value` and `--dry-run`.
struct Args(Vec<String>);

impl Args {
    fn take(&mut self, name: &str) -> Result<Option<String>> {
        let Some(i) = self.0.iter().position(|a| a == name) else { return Ok(None) };
        if i + 1 == self.0.len() {
            return Err(format!("{name} needs a value").into());
        }
        self.0.remove(i);
        Ok(Some(self.0.remove(i)))
    }

    fn flag(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() < before
    }

    fn end(self) -> Result<()> {
        if self.0.is_empty() { Ok(()) } else { Err(format!("unknown: {}", self.0.join(" ")).into()) }
    }
}

fn run() -> Result<()> {
    let mut args = Args(std::env::args().skip(1).collect());
    let command = if args.0.is_empty() { String::new() } else { args.0.remove(0) };
    match command.as_str() {
        "package" => {
            let (target, exe) = (args.take("--target")?, args.take("--exe")?);
            args.end()?;
            package::run(target.as_deref().unwrap_or(std::env::consts::OS), exe.map(PathBuf::from))
        }
        "publish" => {
            let (notes, branch, api) = (args.take("--notes")?, args.take("--ref")?, args.take("--api")?);
            let dry_run = args.flag("--dry-run");
            args.end()?;
            let notes = notes.map(std::fs::read_to_string).transpose()?;
            let gitlab = publish::GitLab::new(api, dry_run)?;
            let notes = notes.unwrap_or_else(|| format!("Release {VERSION}"));
            if !dist().join(update::WINDOWS_PACKAGE).is_file() {
                return Err("run `cargo xtask package` for both systems first".into());
            }
            publish::run(&gitlab, &dist(), &notes, branch)
        }
        _ => Err("use: cargo xtask package | publish, see xtask/src/main.rs".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
