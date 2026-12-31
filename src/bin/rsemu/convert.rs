//! Convert a single source unit. Resolution, includes and media belong
//! to a build, not to a syntax-preserving round trip.

use rsemu::machine::projection::{from_json, to_json};
use std::process::ExitCode;

const USAGE: &str = "usage: rsemu convert <machine|-> [--json | --machine]";

pub(super) fn command(args: &[String]) -> ExitCode {
    let (path, mode) = match args {
        [help] if help == "--help" || help == "-h" => {
            return super::listing(|out| writeln!(out, "{USAGE}"));
        }
        [path] => (path, None),
        [path, mode] if matches!(mode.as_str(), "--json" | "--machine") => (path, Some(mode)),
        [mode, path] if matches!(mode.as_str(), "--json" | "--machine") => (path, Some(mode)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let input = if path == "-" {
        std::io::read_to_string(std::io::stdin().lock())
            .map_err(|e| format!("cannot read stdin: {e}"))
    } else if mode.is_some_and(|m| m == "--machine") {
        std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
    } else {
        super::load_description(path).map(|(_, source)| source)
    };
    let converted = input.and_then(|text| {
        let machine = mode.map_or_else(|| text.trim_start().starts_with('{'), |m| m == "--machine");
        if machine {
            from_json(path, &text)
        } else {
            to_json(path, &text)
        }
    });
    match converted {
        Ok(text) => super::listing(|out| out.write_all(text.as_bytes())),
        Err(message) => {
            eprintln!("rsemu: {message}");
            ExitCode::from(2)
        }
    }
}
