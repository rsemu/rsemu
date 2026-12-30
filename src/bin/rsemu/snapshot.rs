//! Offline inspection of native snapshot containers. No operation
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
    let (verb, path, extra) = match args {
        [verb, path] if matches!(verb.as_str(), "info" | "hash") => (verb, path, None),
        [verb, path, extra] if matches!(verb.as_str(), "diff" | "extract") => {
            (verb, path, Some(extra))
        }
        _ => {
            return Err(
                "usage: rsemu snapshot info <file> | hash <file> | diff <before> <after> | extract <file> <path>".into(),
            );
        }
    };
    let read = |path: &str| std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let before = read(path)?;
    let a = StateReader::new(&before).map_err(|e| format!("{path}: {e}"))?;
    if verb == "hash" {
        // Same FNV-1a as Machine::state_hash. Hash the bytes on disk,
        // including the header, before any version migrations.
        let hash = before.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &byte| {
            (h ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        return Ok(super::listing(|out| writeln!(out, "{hash:#018x}")));
    }
    let Some(other) = extra else {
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
            for region in shape.regions() {
                writeln!(
                    out,
                    "region {:?}/{:?} at {:#x}, {:#x} bytes",
                    region.space, region.name, region.base, region.size
                )?;
            }
            for (path, class) in shape.devices() {
                if a.find(path).is_none() {
                    writeln!(out, "device {path:?} {class:?} without a chunk")?;
                }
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
    if verb == "extract" {
        let (_, _, payload) = a.load_raw(other).map_err(|e| format!("{path}: {e}"))?;
        return Ok(super::listing(|out| out.write_all(payload)));
    }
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
                let offset = first_difference(left, right);
                if (ac, av) == (bc, bv) && offset.is_none() {
                    continue;
                }
                write!(
                    out,
                    "~ {path:?} {ac:?} v{av}, {} bytes -> {bc:?} v{bv}, {} bytes",
                    left.len(),
                    right.len()
                )?;
                if let Some(offset) = offset {
                    write!(out, ", first payload difference at {offset:#x}")?;
                }
                writeln!(out)?;
            }
            (Err(_), Err(_)) => unreachable!("path came from at least one index"),
        }
    }
    Ok(())
}

/// Large RAM chunks often differ in just a few bytes. Compare whole
/// blocks at slice speed and walk only the first unequal block bytewise.
fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    const BLOCK: usize = 4096;
    let common = a.len().min(b.len());
    for (i, (x, y)) in a[..common]
        .chunks(BLOCK)
        .zip(b[..common].chunks(BLOCK))
        .enumerate()
    {
        if x != y {
            return x
                .iter()
                .zip(y)
                .position(|(x, y)| x != y)
                .map(|j| i * BLOCK + j);
        }
    }
    (a.len() != b.len()).then_some(common)
}
