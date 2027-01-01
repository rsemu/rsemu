//! Offline inspection of native and browser snapshot containers. No operation
//! needs the original machine, media, device classes or migration code.

use std::io::{self, Write};
use std::process::ExitCode;

use rsemu_core::state::StateReader;

const USAGE: &str = "usage: rsemu snapshot info <file> | hash <file> | raw <file>
    diff <before> <after> [--pages]
    extract <file> <path> [--offset <bytes>] [--length <bytes>]
Reads native snapshots or browser downloads. Offsets are within the stored
chunk payload, including any device-specific prefixes. Sizes accept decimal,
hexadecimal (0x) and binary units (K, M, G). The default is the whole payload.
--pages groups adjacent changed 4 KiB blocks into half-open byte ranges.";

pub(super) fn command(args: &[String]) -> ExitCode {
    if matches!(args, [arg] if arg == "--help" || arg == "-h") {
        return super::listing(|out| writeln!(out, "{USAGE}"));
    }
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
    let [verb, path, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (extra, pages) = match (verb.as_str(), rest) {
        ("info" | "hash" | "raw", []) => (None, false),
        ("diff", [other]) | ("extract", [other, ..]) => (Some(other), false),
        ("diff", [other, flag]) if flag == "--pages" => (Some(other), true),
        _ => return Err(USAGE.into()),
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
        let bytes = select_bytes(payload, &rest[1..])?;
        return Ok(super::listing(|out| out.write_all(bytes)));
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
            diff(out, &a, &b, pages)
        }
    });
    Ok(ExitCode::FAILURE)
}

/// Validate the complete request before emitting any binary output.
fn select_bytes<'a>(payload: &'a [u8], args: &[String]) -> Result<&'a [u8], String> {
    let (mut offset, mut length) = (None, None);
    let mut remaining = args;
    while let [flag, value, rest @ ..] = remaining {
        let place = match flag.as_str() {
            "--offset" if offset.is_none() => &mut offset,
            "--length" if length.is_none() => &mut length,
            _ => return Err(USAGE.into()),
        };
        let size = rsemu_core::props::parse_size(value).map_err(|e| format!("{flag}: {e}"))?;
        *place =
            Some(usize::try_from(size).map_err(|_| format!("{flag} too large for this host"))?);
        remaining = rest;
    }
    if !remaining.is_empty() {
        return Err(USAGE.into());
    }
    let start = offset.unwrap_or(0);
    let tail = payload
        .get(start..)
        .ok_or_else(|| format!("offset {start} exceeds payload size {}", payload.len()))?;
    let count = length.unwrap_or(tail.len());
    tail.get(..count).ok_or_else(|| {
        format!(
            "requested {count} bytes at offset {start}, only {} available",
            tail.len()
        )
    })
}

fn diff(
    out: &mut dyn Write,
    a: &StateReader<'_>,
    b: &StateReader<'_>,
    pages: bool,
) -> io::Result<()> {
    let shape = a.diff_shape(b.shape());
    if !shape.is_empty() {
        writeln!(out, "{shape}")?;
    }
    // The reader already enforces ascending unique paths. Merge its
    // two indexes directly. In particular an added or removed device
    // never needs a lookup or a missing-chunk error on the other side.
    let mut before = a.chunks().peekable();
    let mut after = b.chunks().peekable();
    loop {
        use std::cmp::Ordering;
        let order = match (before.peek(), after.peek()) {
            (Some(left), Some(right)) => left.path.cmp(right.path),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => break,
        };
        match order {
            Ordering::Less | Ordering::Greater => {
                let (sign, chunk) = if order == Ordering::Less {
                    ('-', before.next().unwrap())
                } else {
                    ('+', after.next().unwrap())
                };
                writeln!(
                    out,
                    "{sign} {:?} {:?} v{}, {} bytes",
                    chunk.path, chunk.class, chunk.version, chunk.len
                )?;
            }
            Ordering::Equal => {
                let path = before.next().unwrap().path;
                after.next();
                let (ac, av, left) = a.load_raw(path).expect("path in first index");
                let (bc, bv, right) = b.load_raw(path).expect("path in second index");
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
                if pages && let Some(first) = offset {
                    changed_pages(out, left, right, first)?;
                }
            }
        }
    }
    Ok(())
}

const BLOCK: usize = 4096;

/// Skip the equal prefix found by first_difference. A missing tail differs
/// even from zero-filled bytes. Coalesce consecutive pages as we go, so
/// reporting a large changed RAM chunk takes constant extra space.
fn changed_pages(out: &mut dyn Write, a: &[u8], b: &[u8], first: usize) -> io::Result<()> {
    let size = a.len().max(b.len());
    let mut run = None;
    for start in (first / BLOCK * BLOCK..size).step_by(BLOCK) {
        let end = (start + BLOCK).min(size);
        let left = &a[start.min(a.len())..end.min(a.len())];
        let right = &b[start.min(b.len())..end.min(b.len())];
        if left != right {
            run.get_or_insert(start);
        } else if let Some(begin) = run.take() {
            writeln!(out, "  payload pages {begin:#x}..{start:#x}")?;
        }
    }
    if let Some(begin) = run {
        writeln!(out, "  payload pages {begin:#x}..{size:#x}")?;
    }
    Ok(())
}

/// Large RAM chunks often differ in just a few bytes. Compare whole
/// blocks at slice speed and walk only the first unequal block bytewise.
pub(super) fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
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
