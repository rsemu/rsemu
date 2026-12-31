//! Static checks and inspection of a board after parameter expansion.

#[path = "validate/graph.rs"]
mod graph;

use std::io::{self, Write};
use std::process::ExitCode;

use rsemu_core::machine::resolver::{ClockParent, MapTarget, Mapping, ObjectId, Pin, Tie, Wire};
use rsemu_core::machine::{MachinePlan, Resolved, media_slots, optional_media_slots};

const USAGE: &str = "usage: rsemu validate <machine|-> [-p name=value]...
    [--clocks] [--devices] [--map] [--map-at [space:]address]
    [--wires] [--wires-for device[.port]] [--all] [--dot]
Read machine syntax from a board, file or stdin (-). Check the expanded
description and list media slots. --all prints all four listings.
--map-at finds every window containing a decimal or 0x-prefixed address.
--wires-for lists connections to or from one device or pin, including rails.
--dot prints a Graphviz graph. Use the listing flags to restrict the graph.
No media or devices are opened. Device constructors can impose further checks.";

struct Location {
    space: Option<String>,
    address: u64,
}

impl Location {
    fn parse(s: &str) -> Result<Self, String> {
        let (space, number) = match s.rsplit_once(':') {
            None => (None, s),
            Some(("", _)) => return Err("missing address space before ':'".into()),
            Some((name, number)) => (Some(name.to_owned()), number),
        };
        let address = match number
            .strip_prefix("0x")
            .or_else(|| number.strip_prefix("0X"))
        {
            Some(hex) => u64::from_str_radix(hex, 16),
            None => number.parse(),
        }
        .map_err(|_| format!("invalid address {number:?}"))?;
        Ok(Self { space, address })
    }
}

#[derive(Default)]
struct Show {
    clocks: bool,
    devices: bool,
    map: bool,
    map_at: Option<Location>,
    wires: bool,
    wires_for: Option<String>,
}

impl Show {
    const ALL: Self = Self {
        clocks: true,
        devices: true,
        map: true,
        map_at: None,
        wires: true,
        wires_for: None,
    };

    fn mappings<'a>(&'a self, board: &'a Resolved) -> impl Iterator<Item = &'a Mapping> {
        board.maps.iter().filter(|m| {
            let Some(loc) = &self.map_at else {
                return true;
            };
            loc.space
                .as_ref()
                .is_none_or(|name| *name == board.spaces[m.space.0 as usize].name)
                && loc
                    .address
                    .checked_sub(m.base)
                    .is_some_and(|offset| offset < m.size)
        })
    }

    fn range(&self, m: &Mapping) -> String {
        let mut text = format!("{:#x} size {:#x}", m.base, m.size);
        if let Some(loc) = &self.map_at {
            text.push_str(&format!(" (offset {:#x})", loc.address - m.base));
        }
        text
    }

    fn matches(&self, board: &Resolved, pin: &Pin) -> bool {
        let Some(name) = &self.wires_for else {
            return true;
        };
        let device = object(board, pin.object);
        name == device
            || name.strip_prefix(device).and_then(|s| s.strip_prefix('.'))
                == Some(pin.port.as_str())
    }

    fn connections<'a>(&'a self, board: &'a Resolved) -> impl Iterator<Item = &'a Wire> {
        board
            .wires
            .iter()
            .filter(|w| self.matches(board, &w.from) || self.matches(board, &w.to))
    }

    fn ties<'a>(&'a self, board: &'a Resolved) -> impl Iterator<Item = &'a Tie> {
        board.ties.iter().filter(|t| self.matches(board, &t.to))
    }
}

pub(super) fn command(args: &[String]) -> ExitCode {
    if matches!(args, [arg] if arg == "-h" || arg == "--help") {
        return super::listing(|out| writeln!(out, "{USAGE}"));
    }
    match inspect(args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("rsemu: {message}");
            ExitCode::from(2)
        }
    }
}

fn inspect(args: &[String]) -> Result<ExitCode, String> {
    let [path, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let catalog = super::shipped().map_err(|e| e.to_string())?;
    let registry = catalog.registry();
    let mut options = catalog.build_options();
    let mut dot = false;
    let mut show = Show::default();
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "-p" | "--param" => {
                let (key, value) = super::parameter(rest.next().ok_or(USAGE)?)?;
                options = options.with_param(key, value);
            }
            "--dot" => dot = true,
            "--clocks" => show.clocks = true,
            "--devices" => show.devices = true,
            "--map" => show.map = true,
            "--map-at" => {
                if show.map_at.is_some() {
                    return Err("use --map-at once".into());
                }
                show.map_at = Some(Location::parse(rest.next().ok_or(USAGE)?)?);
                show.map = true;
            }
            "--wires" => show.wires = true,
            "--wires-for" => {
                if show.wires_for.is_some() {
                    return Err("use --wires-for once".into());
                }
                show.wires_for = Some(rest.next().ok_or(USAGE)?.clone());
                show.wires = true;
            }
            "--all" => {
                show = Show {
                    map_at: show.map_at,
                    wires_for: show.wires_for,
                    ..Show::ALL
                }
            }
            _ => return Err(format!("unknown validate option {flag:?}\n{USAGE}")),
        }
    }
    let (name, text) = if path == "-" {
        ("<stdin>".into(), super::read_stdin()?)
    } else {
        super::load_description(path)?
    };
    let plan = match MachinePlan::resolve(&name, &text, &options) {
        Ok(plan) => plan,
        Err(e) => return Ok(super::fail(&e)),
    };
    if let Err(e) = plan.validate(registry, &options) {
        return Ok(super::fail(&e));
    }
    let board = plan.resolved();
    if let Some(loc) = &show.map_at {
        if let Some(space) = &loc.space
            && !board.spaces.iter().any(|s| s.name == *space)
        {
            return Err(format!(
                "unknown address space {space:?} in {:?}",
                board.name
            ));
        }
        if show.mappings(board).next().is_none() {
            return Err(format!(
                "no mapping at {:#x} in {:?}",
                loc.address, board.name
            ));
        }
    }
    if let Some(name) = &show.wires_for
        && show.connections(board).next().is_none()
        && show.ties(board).next().is_none()
    {
        return Err(format!(
            "no wires connected to {name:?} in {:?}",
            board.name
        ));
    }
    if dot {
        if !show.clocks && !show.map && !show.wires && !show.devices {
            show = Show::ALL;
        }
        return Ok(super::listing(|out| graph::write(out, board, &show)));
    }
    Ok(super::listing(|out| {
        writeln!(
            out,
            "{:?} passed static checks (oscillators={} spaces={} devices={} mappings={} wires={} ties={})",
            board.name,
            board.oscillators.len(),
            board.spaces.len(),
            board.objects.len(),
            board.maps.len(),
            board.wires.len(),
            board.ties.len()
        )?;
        // These are the description's slots. The run command can supply
        // defaults, including a built-in monitor or an empty drive.
        for (label, slots) in [
            ("media", media_slots(board, registry)),
            ("optional media", optional_media_slots(board, registry)),
        ] {
            for slot in slots {
                writeln!(out, "{label} {slot:?}  {}", super::media_flag(&slot))?;
            }
        }
        details(out, board, &show)
    }))
}

fn object(board: &Resolved, id: ObjectId) -> &str {
    &board.objects[id.0 as usize].name
}

fn target(out: &mut dyn Write, board: &Resolved, t: &MapTarget) -> io::Result<()> {
    match t {
        MapTarget::Region {
            object: id, region, ..
        } => {
            write!(out, "{}", object(board, *id))?;
            if let Some(region) = region {
                write!(out, ".{region}")?;
            }
            Ok(())
        }
        MapTarget::Alias { inner, offset, .. } => {
            write!(out, "alias(")?;
            target(out, board, inner)?;
            write!(out, ", {offset:#x})")
        }
        MapTarget::Mirror { inner, .. } => {
            write!(out, "mirror(")?;
            target(out, board, inner)?;
            write!(out, ")")
        }
        MapTarget::Split { reads, writes, .. } => {
            write!(out, "split(")?;
            target(out, board, reads)?;
            write!(out, ", ")?;
            target(out, board, writes)?;
            write!(out, ")")
        }
    }
}

fn details(out: &mut dyn Write, board: &Resolved, show: &Show) -> io::Result<()> {
    if show.clocks {
        for osc in &board.oscillators {
            writeln!(out, "osc {} = {} Hz", osc.name, osc.hz)?;
        }
        for dev in &board.objects {
            if let Some(clock) = &dev.clock {
                let source = match clock.parent {
                    ClockParent::Osc(id) => &board.oscillators[id.0 as usize].name,
                    ClockParent::Object(id) => object(board, id),
                };
                writeln!(
                    out,
                    "clock {} = {} * {} / {}",
                    dev.name, source, clock.mul, clock.div
                )?;
            }
        }
    }
    if show.devices {
        for dev in &board.objects {
            writeln!(out, "object {} {:?}", dev.name, dev.class)?;
        }
    }
    if show.map {
        for mapping in show.mappings(board) {
            let space = &board.spaces[mapping.space.0 as usize].name;
            write!(out, "map {space} {} = ", show.range(mapping))?;
            target(out, board, &mapping.target)?;
            writeln!(out)?;
        }
    }
    if show.wires {
        let pin = |p: &Pin| format!("{}.{}", object(board, p.object), p.port);
        for w in show.connections(board) {
            writeln!(out, "wire {} -> {}", pin(&w.from), pin(&w.to))?;
        }
        for tie in show.ties(board) {
            writeln!(out, "wire {} -> {}", tie.rail.name(), pin(&tie.to))?;
        }
    }
    Ok(())
}
