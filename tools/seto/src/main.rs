//! `seto`: the Seto package manager and build tool.

mod commands;
mod edit;
mod fetch;
mod lockfile;
mod manifest;
mod resolve;
mod sched;
mod semver;
mod sha256;
mod toml;
mod workspace;

/// A progress line on stderr: a right-aligned verb followed by what it applies to.
pub fn status(verb: &str, msg: &str) {
    eprintln!("{verb:>12} {msg}");
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match commands::dispatch(&argv) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("seto: error: {e}");
            std::process::exit(1);
        }
    }
}
