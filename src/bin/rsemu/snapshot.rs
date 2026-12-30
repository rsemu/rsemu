//! Offline inspection of native snapshot containers. Neither operation
//! needs the original machine, media, device classes or migration code.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::process::ExitCode;

use rsemu_core::state::StateReader;

pub(super) fn command(args: &[String]) -> ExitCode {
    match inspect(args) {
        Ok(status) => status,
        Err(message) => {
            eprintln!("rsemu: {message}");
            ExitCode::from(2)
        }
    }
}

fn inspect(args: &[String]) -> Result<ExitCode, String> {
    let (path, other) = match args {
        [verb, path] if verb == "info" => (path, None),
        [verb, path, other] if verb == "diff" => (path, Some(other)),
        _ => {
            return Err(
                "usage: rsemu snapshot info <file> | snapshot diff <before> <after>".into(),
            );
        }
    };
    let read = |path: &str| std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let before = read(path)?;
    let a = StateReader::new(&before).map_err(|e| format!("{path}: {e}"))?;
    let Some(other) = other else {
        return Ok(super::listing(|out| {
            let shape = a.shape();
            writeln!(
                out,
                "{} bytes, {} devices, {} regions, {} chunks",
                before.len(),
                shape.devices().len(),
                shape.regions().len(),
                a.chunks().count()
            )?;
            for arch in shape.arches() {
                writeln!(out, "architecture {arch:?}")?;
            }
            for feature in shape.features() {
                writeln!(out, "feature {feature:?}")?;
            }
            for c in a.chunks() {
                writeln!(
                    out,
                    "{:>12} bytes  {:?}  {:?} v{}",
                    c.len, c.path, c.class, c.version
                )?;
            }
            Ok(())
        }));
    };
    let after = read(other)?;
    let b = StateReader::new(&after).map_err(|e| format!("{other}: {e}"))?;
    if before == after {
        return Ok(super::listing(|out| writeln!(out, "identical snapshots")));
    }
    // Establish the result before printing so piping through head cannot
    // turn a difference into success.
    let _ = super::listing(|out| diff(out, &a, &b));
    Ok(ExitCode::FAILURE)
}

fn diff(out: &mut dyn Write, a: &StateReader<'_>, b: &StateReader<'_>) -> io::Result<()> {
    let shape = a.diff_shape(b.shape());
    if !shape.is_empty() {
        writeln!(out, "{shape}")?;
    }
    let paths: BTreeSet<_> = a.chunks().chain(b.chunks()).map(|c| c.path).collect();
    for path in paths {
        match (a.load_raw(path), b.load_raw(path)) {
            (Ok((class, version, bytes)), Err(_)) => writeln!(
                out,
                "- {path:?} {class:?} v{version}, {} bytes",
                bytes.len()
            )?,
            (Err(_), Ok((class, version, bytes))) => writeln!(
                out,
                "+ {path:?} {class:?} v{version}, {} bytes",
                bytes.len()
            )?,
            (Ok((ac, av, left)), Ok((bc, bv, right))) => {
                let changed = left != right;
                if (ac, av) == (bc, bv) && !changed {
                    continue;
                }
                write!(
                    out,
                    "~ {path:?} {ac:?} v{av}, {} bytes -> {bc:?} v{bv}, {} bytes",
                    left.len(),
                    right.len()
                )?;
                if changed {
                    let offset = left
                        .iter()
                        .zip(right)
                        .position(|(x, y)| x != y)
                        .unwrap_or_else(|| left.len().min(right.len()));
                    write!(out, ", first payload difference at {offset:#x}")?;
                }
                writeln!(out)?;
            }
            (Err(_), Err(_)) => unreachable!("path came from at least one index"),
        }
    }
    Ok(())
}
