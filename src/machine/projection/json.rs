//! The projection uses only single-key objects, arrays and strings.
//! Accept the JSON escapes and whitespace for these types. No other
//! JSON value can occur in a machine projection.

use super::Node;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

fn quoted(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn line(out: &mut String, depth: usize) {
    out.push('\n');
    out.extend(core::iter::repeat_n(' ', depth * 2));
}

pub(super) fn write(node: &Node, source: &str, out: &mut String, depth: usize) -> Option<()> {
    out.push('{');
    quoted(&node.key, out);
    out.push_str(": ");
    if let Some(children) = &node.children {
        out.push('[');
        let mut at = node.start;
        for (index, child) in children.iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            if at != child.start {
                line(out, depth + 1);
                quoted(source.get(at..child.start)?, out);
                out.push(',');
            }
            line(out, depth + 1);
            write(child, source, out, depth + 1)?;
            at = child.end;
        }
        if at != node.end {
            if !children.is_empty() {
                out.push(',');
            }
            line(out, depth + 1);
            quoted(source.get(at..node.end)?, out);
        }
        if node.start != node.end {
            line(out, depth);
        }
        out.push(']');
    } else {
        quoted(source.get(node.start..node.end)?, out);
    }
    out.push('}');
    Some(())
}

pub(super) fn read(text: &str) -> Result<(Node, String), String> {
    let mut reader = Reader { text, pos: 0 };
    let mut source = String::new();
    let root = reader.node(0, &mut source)?;
    reader.space();
    if reader.pos != text.len() {
        return Err(reader.error("trailing input"));
    }
    Ok((root, source))
}

struct Reader<'a> {
    text: &'a str,
    pos: usize,
}

impl Reader<'_> {
    fn error(&self, message: &str) -> String {
        format!("JSON byte {}: {message}", self.pos)
    }

    fn space(&mut self) {
        while matches!(
            self.text.as_bytes().get(self.pos),
            Some(b' ' | b'\n' | b'\r' | b'\t')
        ) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, token: u8) -> bool {
        self.space();
        if self.text.as_bytes().get(self.pos) == Some(&token) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: u8) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.error(&format!("expected '{}'", char::from(token))))
        }
    }

    fn node(&mut self, depth: u32, source: &mut String) -> Result<Node, String> {
        // The outer object, a property/argument and a field may sit
        // outside the parser's own statement nesting limit.
        if depth > rsemu_core::machine::parser::MAX_DEPTH + 4 {
            return Err(self.error("too many nested nodes"));
        }
        self.expect(b'{')?;
        let mut key = String::new();
        self.string(&mut key)?;
        self.expect(b':')?;
        let start = source.len();
        let children = if self.eat(b'[') {
            let mut items = Vec::new();
            if !self.eat(b']') {
                loop {
                    self.space();
                    if self.text.as_bytes().get(self.pos) == Some(&b'{') {
                        items.push(self.node(depth + 1, source)?);
                    } else {
                        self.string(source)?;
                    }
                    if self.eat(b']') {
                        break;
                    }
                    self.expect(b',')?;
                }
            }
            Some(items)
        } else {
            self.string(source)?;
            None
        };
        self.expect(b'}')?;
        Ok(Node {
            key,
            start,
            end: source.len(),
            children,
        })
    }

    fn string(&mut self, out: &mut String) -> Result<(), String> {
        self.expect(b'"')?;
        loop {
            let begin = self.pos;
            let bytes = self.text.as_bytes();
            // Only ASCII can end this run, so both ends are UTF-8
            // boundaries. Copy ordinary text in a single slice.
            while let Some(0x20..=0xff) = bytes.get(self.pos) {
                if matches!(bytes[self.pos], b'"' | b'\\') {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.text[begin..self.pos]);
            match bytes.get(self.pos) {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'\\') => self.pos += 1,
                Some(_) => return Err(self.error("unescaped control character")),
                None => return Err(self.error("unterminated string")),
            }
            let escape = *bytes
                .get(self.pos)
                .ok_or_else(|| self.error("missing escape"))?;
            self.pos += 1;
            out.push(match escape {
                b'"' | b'/' | b'\\' => char::from(escape),
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => self.unicode()?,
                _ => return Err(self.error("unknown string escape")),
            });
        }
    }

    fn hex(&mut self) -> Result<u32, String> {
        let mut value = 0;
        for _ in 0..4 {
            let Some(digit) = self
                .text
                .as_bytes()
                .get(self.pos)
                .and_then(|b| char::from(*b).to_digit(16))
            else {
                return Err(self.error("expected four hexadecimal digits"));
            };
            self.pos += 1;
            value = (value << 4) | digit;
        }
        Ok(value)
    }

    fn unicode(&mut self) -> Result<char, String> {
        let mut value = self.hex()?;
        if (0xd800..=0xdbff).contains(&value) {
            if !self.text[self.pos..].starts_with("\\u") {
                return Err(self.error("expected a low surrogate"));
            }
            self.pos += 2;
            let lo = self.hex()?;
            if !(0xdc00..=0xdfff).contains(&lo) {
                return Err(self.error("invalid low surrogate"));
            }
            value = 0x10000 + ((value - 0xd800) << 10) + lo - 0xdc00;
        }
        char::from_u32(value).ok_or_else(|| self.error("invalid Unicode escape"))
    }
}
