//! Offline inspection of native and browser snapshot containers. No operation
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

pub(super) const WEB_MAGIC: &[u8] = b"RSEMUWEB";

/// Browser v1 (web/src/state-file.js) adds a media identity to the
/// native container. Borrow the payload in place even for large boards.
fn unpack(file: &[u8]) -> Result<(Option<&str>, &[u8]), &'static str> {
    let Some(rest) = file.strip_prefix(WEB_MAGIC) else {
        return Ok((None, file));
    };
    let Some((version, rest)) = rest.split_first_chunk::<4>() else {
        return Err("truncated browser save header");
    };
    if u32::from_le_bytes(*version) != 1 {
        return Err("unsupported browser save version");
    }
    let Some((size, rest)) = rest.split_first_chunk::<4>() else {
        return Err("truncated browser save header");
    };
    let (key, raw) = rest
        .split_at_checked(u32::from_le_bytes(*size) as usize)
        .ok_or("truncated browser media key")?;
    if key.is_empty() {
        return Err("missing browser media key");
    }
    let key = std::str::from_utf8(key).map_err(|_| "browser media key is not UTF-8")?;
    Ok((Some(key), raw))
}

fn inspect(args: &[String]) -> Result<ExitCode, String> {
    let (verb, path, extra) = match args {
        [verb, path] if matches!(verb.as_str(), "info" | "hash" | "raw") => (verb, path, None),
        [verb, path, extra] if matches!(verb.as_str(), "diff" | "extract") => {
            (verb, path, Some(extra))
        }
        _ => {
            return Err(
                "usage: rsemu snapshot info <file> | hash <file> | raw <file> | diff <before> <after> | extract <file> <path>".into(),
            );
        }
    };
    let read = |path: &str| std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"));
    let first = read(path)?;
    let (key, before) = unpack(&first).map_err(|e| format!("{path}: {e}"))?;
    let a = StateReader::new(before).map_err(|e| format!("{path}: {e}"))?;
    if verb == "raw" {
        return Ok(super::listing(|out| out.write_all(before)));
    }
    if verb == "hash" {
        let hash =
            rsemu_core::machine::Machine::snapshot_hash(&a).map_err(|e| format!("{path}: {e}"))?;
        return Ok(super::listing(|out| writeln!(out, "{hash:#018x}")));
    }
    let Some(other) = extra else {
        return Ok(super::listing(|out| {
            if let Some(key) = key {
                writeln!(out, "browser save v1, media key {key:?}")?;
            }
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
    let second = read(other)?;
    let (other_key, after) = unpack(&second).map_err(|e| format!("{other}: {e}"))?;
    let b = StateReader::new(after).map_err(|e| format!("{other}: {e}"))?;
    let same_state = before == after;
    if key == other_key && same_state {
        return Ok(super::listing(|out| writeln!(out, "identical snapshots")));
    }
    // Establish the result before printing so piping through head cannot
    // turn a difference into success.
    let _ = super::listing(|out| {
        match (key, other_key) {
            (Some(left), Some(right)) if left != right => {
                writeln!(out, "~ browser media key changed")?
            }
            (None, Some(_)) => writeln!(out, "+ browser media key")?,
            (Some(_), None) => writeln!(out, "- browser media key")?,
            _ => {}
        }
        if same_state {
            writeln!(out, "identical native payloads")
        } else {
            diff(out, &a, &b)
        }
    });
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
pub(super) fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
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
