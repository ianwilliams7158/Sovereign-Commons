// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sovereign Commons reference node.
//!
//! Stage 1 (build and preservation foundation): this binary exists so that the
//! reproducible build, signing and verification pipeline has something real to
//! build on every platform. It has no network, storage or governance functions yet.

use std::io::Write;
use std::process::ExitCode;

const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The documents this build implements, as recorded in specs/MANIFEST.sha256.
const SPECIFICATIONS: &[(&str, &str)] = &[
    ("SC-AUTH-001", "Constitution, Draft 0.7"),
    (
        "SC-AUTH-002",
        "Technical Specification, Version 1.0 Candidate Revision 6",
    ),
    ("SC-AUTH-003", "Contribution Licence, Version 1.0"),
    (
        "SC-REF-001",
        "Starter Communities and Seed Classification, Version 1.0",
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Action {
    About,
    Version,
    Help,
    Unknown(String),
}

fn parse(args: &[String]) -> Action {
    match args.first().map(String::as_str) {
        None | Some("about") => Action::About,
        Some("--version") | Some("-V") | Some("version") => Action::Version,
        Some("--help") | Some("-h") | Some("help") => Action::Help,
        Some(other) => Action::Unknown(other.to_string()),
    }
}

fn about() -> String {
    let mut text = format!(
        "{NAME} {VERSION}\n\
         Sovereign Commons reference node.\n\
         \n\
         This is a Stage 1 build (build and preservation foundation). It proves the\n\
         reproducible build and verification pipeline. It has no network, storage or\n\
         governance functions yet.\n\
         \n\
         Built against:\n"
    );
    for (id, title) in SPECIFICATIONS {
        text.push_str(&format!("  {id:<11}  {title}\n"));
    }
    text.push_str("\nLicence: AGPL-3.0-or-later\n");
    text
}

fn help() -> String {
    format!(
        "Usage: {NAME} [COMMAND]\n\
         \n\
         Commands:\n\
         \x20 about        What this build is and which specifications it targets (default)\n\
         \x20 version      Print the version (also --version, -V)\n\
         \x20 help         Print this help (also --help, -h)\n"
    )
}

/// Runs the command line and returns the exit code with what to print.
fn run(args: &[String]) -> (u8, String, String) {
    match parse(args) {
        Action::About => (0, about(), String::new()),
        Action::Version => (0, format!("{NAME} {VERSION}\n"), String::new()),
        Action::Help => (0, help(), String::new()),
        Action::Unknown(arg) => (
            2,
            String::new(),
            format!("{NAME}: unknown command '{arg}'\n\n{}", help()),
        ),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (code, out, err) = run(&args);
    // A closed pipe is not worth a panic; the exit code still reports the outcome.
    let _ = std::io::stdout().write_all(out.as_bytes());
    let _ = std::io::stderr().write_all(err.as_bytes());
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_arguments_shows_about() {
        let (code, out, err) = run(&args(&[]));
        assert_eq!(code, 0);
        assert!(out.contains("Stage 1 build"));
        assert!(out.contains("SC-AUTH-002"));
        assert!(err.is_empty());
    }

    #[test]
    fn version_flags_agree() {
        for flag in ["--version", "-V", "version"] {
            let (code, out, _) = run(&args(&[flag]));
            assert_eq!(code, 0);
            assert_eq!(out, format!("sc-node {VERSION}\n"));
        }
    }

    #[test]
    fn help_lists_every_command() {
        let (code, out, _) = run(&args(&["--help"]));
        assert_eq!(code, 0);
        for command in ["about", "version", "help"] {
            assert!(out.contains(command), "help is missing {command}");
        }
    }

    #[test]
    fn unknown_command_is_an_error() {
        let (code, out, err) = run(&args(&["serve"]));
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.contains("unknown command 'serve'"));
    }

    #[test]
    fn every_specification_is_listed_in_about() {
        let text = about();
        for (id, title) in SPECIFICATIONS {
            assert!(text.contains(id) && text.contains(title));
        }
    }
}
