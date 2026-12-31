//! Export resolved connections in Graphviz DOT. Only generated IDs enter
//! the grammar. User-supplied names are quoted labels, never HTML or ports.

use super::{MapTarget, Resolved, Show, Write, io};
use rsemu_core::machine::resolver::ClockParent;

fn label(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('"');
    for c in text.chars() {
        match c {
            '\\' | '"' => {
                s.push('\\');
                s.push(c);
            }
            '\n' => s.push_str("\\n"),
            c if c.is_control() => s.extend(c.escape_default()),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

pub(super) fn write(out: &mut dyn Write, board: &Resolved, show: &Show) -> io::Result<()> {
    writeln!(out, "digraph machine {{")?;
    writeln!(out, "  graph [rankdir=LR, label={}];", label(&board.name))?;
    writeln!(out, "  node [shape=box];")?;
    let mut seen = vec![show.devices; board.objects.len()];
    if show.clocks {
        for (i, osc) in board.oscillators.iter().enumerate() {
            let name = label(&format!("{}\n{} Hz", osc.name, osc.hz));
            writeln!(out, "  c{i} [shape=ellipse, label={name}];")?;
        }
        for (i, dev) in board.objects.iter().enumerate() {
            if let Some(clock) = &dev.clock {
                let source = match clock.parent {
                    ClockParent::Osc(id) => format!("c{}", id.0),
                    ClockParent::Object(id) => {
                        seen[id.0 as usize] = true;
                        format!("d{}", id.0)
                    }
                };
                seen[i] = true;
                writeln!(
                    out,
                    "  {source} -> d{i} [color=\"#227459\", label=\"clock {}/{}\"];",
                    clock.mul, clock.div
                )?;
            }
        }
    }
    if show.map {
        let mut visible = vec![show.map_at.is_none(); board.spaces.len()];
        for m in show.mappings(board) {
            visible[m.space.0 as usize] = true;
        }
        for (i, space) in board.spaces.iter().enumerate() {
            if visible[i] {
                writeln!(out, "  s{i} [shape=folder, label={}];", label(&space.name))?;
            }
        }
        for (i, dev) in board.objects.iter().enumerate() {
            if let Some(space) = dev.space
                && visible[space.0 as usize]
            {
                seen[i] = true;
                writeln!(out, "  d{i} -> s{} [label=\"space\"];", space.0)?;
            }
        }
        for m in show.mappings(board) {
            mapping(out, &mut seen, m.space.0, &m.target, &show.range(m))?;
        }
    }
    if show.wires {
        for wire in show.connections(board) {
            let (src, dst) = (wire.from.object.0, wire.to.object.0);
            seen[src as usize] = true;
            seen[dst as usize] = true;
            let ports = label(&format!("{} -> {}", wire.from.port, wire.to.port));
            writeln!(out, "  d{src} -> d{dst} [label={ports}];")?;
        }
        for (i, tie) in show.ties(board).enumerate() {
            let dst = tie.to.object.0;
            seen[dst as usize] = true;
            writeln!(
                out,
                "  t{i} [shape=diamond, label={}];",
                label(tie.rail.name())
            )?;
            writeln!(out, "  t{i} -> d{dst} [label={}];", label(&tie.to.port))?;
        }
    }
    for (i, dev) in board.objects.iter().enumerate() {
        if seen[i] {
            let name = label(&format!("{}\n{}", dev.name, dev.class));
            writeln!(out, "  d{i} [label={name}];")?;
        }
    }
    writeln!(out, "}}")
}

// A split can name two entirely different devices. Carry the path down
// to each leaf, including all enclosing offsets and mirror operations.
fn mapping(
    out: &mut dyn Write,
    seen: &mut [bool],
    space: u32,
    target: &MapTarget,
    path: &str,
) -> io::Result<()> {
    let mut descend =
        |inner: &MapTarget, step: &str| mapping(out, seen, space, inner, &format!("{path} {step}"));
    match target {
        MapTarget::Region { object, region, .. } => {
            let dst = object.0;
            seen[dst as usize] = true;
            let text = match region {
                Some(name) => label(&format!("{path} .{name}")),
                None => label(path),
            };
            writeln!(
                out,
                "  s{space} -> d{dst} [color=\"#325fa6\", label={text}];"
            )
        }
        MapTarget::Alias { inner, offset, .. } => descend(inner, &format!("alias +{offset:#x}")),
        MapTarget::Mirror { inner, .. } => descend(inner, "mirror"),
        MapTarget::Split { reads, writes, .. } => {
            descend(reads, "read")?;
            descend(writes, "write")
        }
    }
}
