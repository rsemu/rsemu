//! Static checks and inspection of a board after parameter expansion.

use std::io::{self, Write};
use std::process::ExitCode;

use rsemu_core::machine::resolver::{MapTarget, ObjectId, Pin};
use rsemu_core::machine::{MachinePlan, Resolved, media_slots, optional_media_slots};

const USAGE: &str = "usage: rsemu validate <machine|-> [-p name=value]...
    [--clocks] [--devices] [--map] [--wires] [--all]
Read machine syntax from a board, file or stdin (-). Check the expanded
description and list media slots. --all prints all four listings.
No media or devices are opened. Device constructors can impose further checks.";

#[derive(Default)]
struct Show {
    clocks: bool,
    devices: bool,
    map: bool,
    wires: bool,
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
    let mut show = Show::default();
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "-p" | "--param" => {
                let (key, value) = super::parameter(rest.next().ok_or(USAGE)?)?;
                options = options.with_param(key, value);
            }
            "--clocks" => show.clocks = true,
            "--devices" => show.devices = true,
            "--map" => show.map = true,
            "--wires" => show.wires = true,
            "--all" => {
                show = Show {
                    clocks: true,
                    devices: true,
                    map: true,
                    wires: true,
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
    }
    if show.devices {
        for dev in &board.objects {
            writeln!(out, "object {} {:?}", dev.name, dev.class)?;
        }
    }
    if show.map {
        for mapping in &board.maps {
            let space = &board.spaces[mapping.space.0 as usize].name;
            write!(
                out,
                "map {space} {:#x} size {:#x} = ",
                mapping.base, mapping.size
            )?;
            target(out, board, &mapping.target)?;
            writeln!(out)?;
        }
    }
    if show.wires {
        let pin = |p: &Pin| format!("{}.{}", object(board, p.object), p.port);
        for w in &board.wires {
            writeln!(out, "wire {} -> {}", pin(&w.from), pin(&w.to))?;
        }
        for tie in &board.ties {
            writeln!(out, "wire {} -> {}", tie.rail.name(), pin(&tie.to))?;
        }
    }
    Ok(())
}
