//! Inspect native input logs without a machine, devices or guest media.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::process::ExitCode;

use rsemu_core::clock::GlobalTime;
use rsemu_core::record::{InputEventRef, InputLogReader, LOG_FORMAT_VERSION};

const USAGE: &str = "usage: rsemu input info <file> | diff <a> <b> | extract <file> <index> |
    list <file> [filters] [--decode] | slice <file> [filters] | merge <a> <b>
filters: [--channel <kind:name>] [--from <time>] [--until <time>]
         [--skip <count>] [--limit <count>]
Times are durations from zero (e.g. 2ms) or @ followed by an exact raw count.
The start is inclusive, the end exclusive. Event indices start at zero.
Skip and limit apply to matching events, in that order.
Use list --decode to include key and pointer values on input channels.
extract writes one raw payload. slice and merge write replay files to stdout.
merge keeps all events in time order, taking a before b at equal times.";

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

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn reader<'a>(path: &str, bytes: &'a [u8]) -> Result<InputLogReader<'a>, String> {
    InputLogReader::new(bytes).map_err(|e| format!("{path}: {e}"))
}

fn next<'a>(
    path: &str,
    events: &mut InputLogReader<'a>,
) -> Result<Option<InputEventRef<'a>>, String> {
    let offset = InputLogReader::position(events);
    events
        .next()
        .transpose()
        .map_err(|e| format!("{path} at byte {offset}: {e}"))
}

fn inspect(args: &[String]) -> Result<ExitCode, String> {
    match args {
        [verb, path] if verb == "info" => info(path, &read(path)?),
        [verb, left, right] if verb == "merge" => merge(left, &read(left)?, right, &read(right)?),
        [verb, left, right] if verb == "diff" => {
            let a = read(left)?;
            let b = read(right)?;
            diff(left, reader(left, &a)?, right, reader(right, &b)?)
        }
        [verb, path, index] if verb == "extract" => {
            let wanted = index
                .parse::<usize>()
                .map_err(|_| format!("invalid event index {index:?}"))?;
            let bytes = read(path)?;
            let mut events = reader(path, &bytes)?;
            let mut payload = None;
            let mut count = 0;
            while let Some(event) = next(path, &mut events)? {
                if count == wanted {
                    payload = Some(event.payload);
                }
                count += 1;
            }
            let payload =
                payload.ok_or_else(|| format!("{path}: no event {wanted} ({count} events)"))?;
            Ok(super::listing(|out| out.write_all(payload)))
        }
        [verb, path, rest @ ..] if verb == "list" || verb == "slice" => {
            let mut filter = Filter::parse(rest)?;
            if verb == "slice" && filter.decode {
                return Err("--decode only applies to input list".into());
            }
            let bytes = read(path)?;
            let events = reader(path, &bytes)?;
            if verb == "slice" {
                return slice(path, &bytes, events, filter);
            }
            // Validate the complete recording before emitting any output,
            // even for --limit 0 or a caller that closes the pipe early.
            let mut check = events.clone();
            while next(path, &mut check)?.is_some() {}
            Ok(super::listing(|out| {
                for (index, event) in events.enumerate() {
                    if filter.limit == 0 {
                        break;
                    }
                    let event = event.map_err(io::Error::other)?;
                    if filter.select(event) {
                        describe(out, index, event, filter.decode)?;
                    }
                }
                Ok(())
            }))
        }
        _ => Err(USAGE.into()),
    }
}

/// Version 1 has an independent header, self-contained tagged events
/// with absolute timestamps and an end marker. Copy runs of retained
/// bytes directly from the validated file. No payload or channel copy,
/// even for a slice that keeps the entire recording.
fn slice(
    path: &str,
    bytes: &[u8],
    mut events: InputLogReader<'_>,
    mut filter: Filter<'_>,
) -> Result<ExitCode, String> {
    const { assert!(LOG_FORMAT_VERSION == 1) };
    // Keep one borrowed span per contiguous run. A single interval
    // uses at most three, including the header and end marker.
    let mut spans = Vec::new();
    let mut start = 0;
    loop {
        let at = InputLogReader::position(&events);
        let Some(event) = next(path, &mut events)? else {
            spans.push(&bytes[start..]);
            break;
        };
        if !filter.select(event) {
            if at > start {
                spans.push(&bytes[start..at]);
            }
            start = InputLogReader::position(&events);
        }
    }
    // Only start writing once the reader has validated the entire file.
    Ok(super::listing(|out| {
        let mut writer = io::BufWriter::new(out);
        for span in spans {
            writer.write_all(span)?;
        }
        writer.flush()
    }))
}

/// Read one tagged event, keeping its exact bytes, including the timestamp.
fn tagged<'a>(
    events: &mut InputLogReader<'a>,
    bytes: &'a [u8],
) -> io::Result<Option<(GlobalTime, &'a [u8])>> {
    let start = InputLogReader::position(events);
    let event = events.next().transpose().map_err(io::Error::other)?;
    Ok(event.map(|e| (e.at, &bytes[start..InputLogReader::position(events)])))
}

/// Stable merge of two logs with absolute timestamps. Validate before
/// writing the header, then keep only one borrowed event from each side.
fn merge(left: &str, a: &[u8], right: &str, b: &[u8]) -> Result<ExitCode, String> {
    const { assert!(LOG_FORMAT_VERSION == 1) };
    let mut x = reader(left, a)?;
    let mut y = reader(right, b)?;
    let mut check = x.clone();
    let end = loop {
        let at = InputLogReader::position(&check);
        if next(left, &mut check)?.is_none() {
            break at;
        }
    };
    let mut check = y.clone();
    while next(right, &mut check)?.is_some() {}
    if !x.shape().diff(y.shape()).is_empty() {
        return Err(format!(
            "cannot merge {left} and {right}: machine shapes differ"
        ));
    }
    Ok(super::listing(|out| {
        let mut writer = io::BufWriter::new(out);
        writer.write_all(&a[..InputLogReader::position(&x)])?;
        let mut next_y = tagged(&mut y, b)?;
        while let Some((at, event)) = tagged(&mut x, a)? {
            while let Some((other, data)) = next_y
                && other < at
            {
                writer.write_all(data)?;
                next_y = tagged(&mut y, b)?;
            }
            writer.write_all(event)?;
        }
        while let Some((_, data)) = next_y {
            writer.write_all(data)?;
            next_y = tagged(&mut y, b)?;
        }
        writer.write_all(&a[end..])?;
        writer.flush()
    }))
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

#[derive(Default)]
struct Stats {
    events: usize,
    bytes: usize,
    first: Option<GlobalTime>,
    last: GlobalTime,
}

impl Stats {
    fn add(&mut self, event: InputEventRef<'_>) {
        self.events += 1;
        self.bytes += event.payload.len();
        self.first.get_or_insert(event.at);
        self.last = event.at;
    }

    fn write(&self, out: &mut dyn Write) -> io::Result<()> {
        write!(
            out,
            "{} event{}, {} payload byte{}",
            self.events,
            plural(self.events),
            self.bytes,
            plural(self.bytes)
        )?;
        if let Some(first) = self.first {
            write!(out, ", first @{}, last @{}", first.raw(), self.last.raw())?;
        }
        writeln!(out)
    }
}

fn info(path: &str, bytes: &[u8]) -> Result<ExitCode, String> {
    let mut events = reader(path, bytes)?;
    let mut total = Stats::default();
    let mut channels = BTreeMap::new();
    while let Some(event) = next(path, &mut events)? {
        total.add(event);
        channels
            .entry((event.kind, event.name))
            .or_insert_with(Stats::default)
            .add(event);
    }
    let shape = events.shape();
    Ok(super::listing(|out| {
        writeln!(
            out,
            "input log v{LOG_FORMAT_VERSION}, {} bytes, {} device{}, {} region{}, {} channel{}",
            bytes.len(),
            shape.devices().len(),
            plural(shape.devices().len()),
            shape.regions().len(),
            plural(shape.regions().len()),
            channels.len(),
            plural(channels.len())
        )?;
        for arch in shape.arches() {
            writeln!(out, "architecture {arch:?}")?;
        }
        total.write(out)?;
        for ((kind, name), stats) in channels {
            write!(out, "{kind:?}:{name:?}  ")?;
            stats.write(out)?;
        }
        Ok(())
    }))
}

fn describe(
    out: &mut dyn Write,
    index: usize,
    event: InputEventRef<'_>,
    decode: bool,
) -> io::Result<()> {
    use rsemu_core::host::input::InputEvent;
    write!(
        out,
        "#{index} @{} ({} ns) {:?}:{:?} {} byte{}",
        event.at.raw(),
        event.at.as_nanos_nearest(),
        event.kind,
        event.name,
        event.payload.len(),
        plural(event.payload.len())
    )?;
    if decode && event.kind == "input" {
        match event.payload.try_into().ok().and_then(InputEvent::decode) {
            Some(InputEvent::Key { keysym, down }) => {
                write!(
                    out,
                    "  key {:#x} {}",
                    keysym.0,
                    if down { "down" } else { "up" }
                )?;
            }
            Some(InputEvent::Pointer { x, y, buttons }) => {
                write!(out, "  pointer {x} {y} {buttons}")?
            }
            _ => write!(out, "  unknown input event")?,
        }
    }
    writeln!(out)
}

fn diff(
    left: &str,
    mut a: InputLogReader<'_>,
    right: &str,
    mut b: InputLogReader<'_>,
) -> Result<ExitCode, String> {
    let shape = a.shape().diff(b.shape());
    let mut index = 0;
    let first = loop {
        let x = next(left, &mut a)?;
        let y = next(right, &mut b)?;
        if x != y {
            break Some((x, y));
        }
        if x.is_none() {
            break None;
        }
        index += 1;
    };
    // A malformed tail on either side takes precedence over a difference.
    while next(left, &mut a)?.is_some() {}
    while next(right, &mut b)?.is_some() {}
    if shape.is_empty() && first.is_none() {
        return Ok(super::listing(|out| writeln!(out, "identical recordings")));
    }
    let _ = super::listing(|out| {
        if !shape.is_empty() {
            writeln!(out, "machine shape differs ({} changes)", shape.len())?;
            for change in shape.differences().iter().take(16) {
                writeln!(out, "  {change:?}")?;
            }
        }
        if let Some((x, y)) = first {
            writeln!(out, "first difference at event #{index}")?;
            for (prefix, event) in [("-", x), ("+", y)] {
                write!(out, "{prefix} ")?;
                match event {
                    Some(event) => describe(out, index, event, false)?,
                    None => writeln!(out, "end of recording")?,
                }
            }
            if let (Some(x), Some(y)) = (x, y)
                && let Some(offset) = super::snapshot::first_difference(x.payload, y.payload)
            {
                writeln!(out, "first payload difference at {offset:#x}")?;
            }
        }
        Ok(())
    });
    Ok(ExitCode::FAILURE)
}

struct Filter<'a> {
    channel: Option<(&'a str, &'a str)>,
    from: GlobalTime,
    until: Option<GlobalTime>,
    skip: usize,
    limit: usize,
    decode: bool,
}

impl<'a> Filter<'a> {
    fn parse(mut args: &'a [String]) -> Result<Self, String> {
        let (mut channel, mut from, mut until, mut limit) = (None, None, None, None);
        let mut skip = None;
        let mut decode = false;
        while let [flag, tail @ ..] = args {
            if flag == "--decode" && !decode {
                decode = true;
                args = tail;
                continue;
            }
            let [value, rest @ ..] = tail else {
                return Err(USAGE.into());
            };
            match flag.as_str() {
                "--channel" if channel.is_none() => {
                    channel = Some(value.split_once(':').ok_or("--channel expects kind:name")?);
                }
                "--from" if from.is_none() => from = Some(rsemu_host::time::parse(value)?),
                "--until" if until.is_none() => until = Some(rsemu_host::time::parse(value)?),
                "--skip" if skip.is_none() => {
                    skip = Some(
                        value
                            .parse::<usize>()
                            .map_err(|_| "--skip expects a non-negative count")?,
                    )
                }
                "--limit" if limit.is_none() => {
                    limit = Some(
                        value
                            .parse::<usize>()
                            .map_err(|_| "--limit expects a non-negative count")?,
                    )
                }
                _ => return Err(format!("unknown or repeated filter {flag:?}\n{USAGE}")),
            }
            args = rest;
        }
        let from = from.unwrap_or(GlobalTime::ZERO);
        if until.is_some_and(|end| end < from) {
            return Err("--until precedes --from".into());
        }
        Ok(Self {
            channel,
            from,
            until,
            skip: skip.unwrap_or(0),
            limit: limit.unwrap_or(usize::MAX),
            decode,
        })
    }

    fn select(&mut self, event: InputEventRef<'_>) -> bool {
        if self.limit == 0
            || event.at < self.from
            || self.until.is_some_and(|end| event.at >= end)
            || self
                .channel
                .is_some_and(|pair| pair != (event.kind, event.name))
        {
            return false;
        }
        if self.skip != 0 {
            self.skip -= 1;
            return false;
        }
        self.limit -= 1;
        true
    }
}
