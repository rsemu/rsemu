//! Lossless, editable JSON for one machine source file.
//!
//! The root is a single-key object named `rsemu.machine.v1`. Its array
//! contains literal text and named syntax nodes in source order.
//! Statements, properties, template parameters and arguments have array
//! bodies. Fields such as `name`, `class` and `value` are strings holding
//! their original spelling, including quotes on a string literal. Gaps
//! retain punctuation, comments, line breaks and indentation.
//!
//! Both directions use the machine parser. No include is opened, no
//! expression is evaluated and no device catalog is required.
//!
//! ```
//! use rsemu::machine::projection::{from_json, to_json};
//! let src = "# demo\nmachine \"board\" { space bus { width = 16 } }\n";
//! let json = to_json("board.machine", src).unwrap();
//! assert_eq!(from_json("board.json", &json).unwrap(), src);
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rsemu_core::machine::ast::{Property, Stmt};
use rsemu_core::machine::{SourceFile, Span, parse};

mod json;

const FORMAT: &str = "rsemu.machine.v1";

/// Project a machine description to JSON, preserving its UTF-8 source.
///
/// # Errors
///
/// Returns the machine parser diagnostic on malformed source.
pub fn to_json(name: &str, source: &str) -> Result<String, String> {
    let root = project(name, source)?;
    let mut out = String::new();
    json::write(&root, source, &mut out, 0)
        .ok_or_else(|| format!("{name}: inconsistent machine source ranges"))?;
    out.push('\n');
    Ok(out)
}

/// Recover a machine description from the JSON projection.
///
/// The reconstructed source must parse back to the same named nodes,
/// in the same order, over the same text ranges. This also checks edits
/// made by tools that do not know the machine grammar.
///
/// # Errors
///
/// Rejects malformed JSON, an unsupported format, invalid machine syntax
/// or fields that do not describe the reconstructed source.
pub fn from_json(name: &str, json: &str) -> Result<String, String> {
    let (root, source) = json::read(json).map_err(|e| format!("{name}: {e}"))?;
    if root.key != FORMAT {
        return Err(format!("{name}: expected {FORMAT:?}, got {:?}", root.key));
    }
    let parsed = project(name, &source)?;
    if parsed != root {
        return Err(format!(
            "{name}: JSON node names or field boundaries disagree with the machine syntax"
        ));
    }
    Ok(source)
}

/// An ordered range of source. A leaf names its complete spelling. A
/// branch can have any number of children, including none. The text in
/// between children stays in the source buffer.
#[derive(Debug, PartialEq, Eq)]
struct Node {
    key: String,
    start: usize,
    end: usize,
    children: Option<Vec<Node>>,
}

fn project(name: &str, text: &str) -> Result<Node, String> {
    // The machine parser represents byte positions as u32.
    if u32::try_from(text.len()).is_err() {
        return Err(format!(
            "{name}: machine source exceeds the 32-bit span range"
        ));
    }
    let file = SourceFile::new(name, text);
    let unit = parse(&file).map_err(|d| d.render(&file))?;
    Ok(Node {
        key: FORMAT.into(),
        start: 0,
        end: text.len(),
        children: Some(unit.stmts.iter().map(statement).collect()),
    })
}

fn node(key: &str, span: Span, children: Option<Vec<Node>>) -> Node {
    Node {
        key: key.into(),
        start: span.start as usize,
        end: span.end as usize,
        children,
    }
}

fn field(key: &str, span: Span) -> Node {
    node(key, span, None)
}

fn properties(out: &mut Vec<Node>, props: &[Property]) {
    for prop in props {
        let fields = alloc::vec![
            field("name", prop.name.span),
            field("value", prop.value.span())
        ];
        out.push(node("property", prop.span, Some(fields)));
    }
}

fn statement(stmt: &Stmt) -> Node {
    let mut parts = Vec::new();
    let tag = match stmt {
        Stmt::Machine(s) => {
            parts.push(field("name", s.name.span));
            if let Some(base) = &s.base {
                parts.push(field("extends", base.span));
            }
            parts.extend(s.body.iter().map(statement));
            "machine"
        }
        Stmt::Param(s) => {
            parts.push(field("name", s.name.span));
            if let Some(default) = &s.default {
                parts.push(field("default", default.span()));
            }
            "param"
        }
        Stmt::Osc(s) => {
            parts.push(field("name", s.name.span));
            parts.push(field("frequency", s.freq.span()));
            parts.push(field("unit", s.unit.span));
            "osc"
        }
        Stmt::Space(s) => {
            parts.push(field("name", s.name.span));
            properties(&mut parts, &s.props);
            "space"
        }
        Stmt::Object(s) => {
            parts.push(field("name", s.name.span));
            parts.push(field("class", s.class.span));
            properties(&mut parts, &s.props);
            "object"
        }
        Stmt::Map(s) => {
            parts.push(field("space", s.space.span));
            parts.push(field("base", s.base.span()));
            parts.push(field("size", s.size.span()));
            parts.push(field("target", s.target.span()));
            properties(&mut parts, &s.props);
            "map"
        }
        Stmt::Wire(s) => {
            parts.push(field("from", s.from.span));
            parts.push(field("to", s.to.span));
            properties(&mut parts, &s.props);
            "wire"
        }
        Stmt::Threading(s) => {
            parts.push(field("mode", s.mode.span));
            "threading"
        }
        Stmt::Quantum(s) => {
            parts.push(field("value", s.value.span()));
            "quantum"
        }
        Stmt::Include(s) => {
            parts.push(field("path", s.path.span));
            "include"
        }
        Stmt::Template(s) => {
            parts.push(field("name", s.name.span));
            for param in &s.params {
                let mut fields = alloc::vec![field("name", param.name.span)];
                if let Some(default) = &param.default {
                    fields.push(field("default", default.span()));
                }
                parts.push(node("parameter", param.span, Some(fields)));
            }
            parts.extend(s.body.iter().map(statement));
            "template"
        }
        Stmt::Instance(s) => {
            parts.push(field("name", s.name.span));
            parts.push(field("template", s.template.span));
            for arg in &s.args {
                let mut fields = Vec::new();
                if let Some(name) = &arg.name {
                    fields.push(field("name", name.span));
                }
                fields.push(field("value", arg.value.span()));
                parts.push(node("argument", arg.span, Some(fields)));
            }
            "instance"
        }
        Stmt::For(s) => {
            parts.push(field("variable", s.var.span));
            parts.push(field("start", s.start.span()));
            parts.push(field("end", s.end.span()));
            parts.extend(s.body.iter().map(statement));
            "for"
        }
        Stmt::Drop(s) => {
            parts.push(field("target", s.target.span));
            "drop"
        }
        Stmt::Replace(s) => {
            parts.push(field("target", s.target.span));
            parts.push(field("class", s.class.span));
            properties(&mut parts, &s.props);
            "replace"
        }
    };
    node(tag, stmt.span(), Some(parts))
}

#[cfg(test)]
mod tests;
