// SPDX-License-Identifier: MIT OR Apache-2.0
//! A reader for STEP physical files (ISO 10303-21), the text format IFC is written in: the
//! `#12=IFCWALL(…);` entities of the DATA section, with their parameters as a tree of values.
//!
//! The file is hostile input: its size, the number of entities, the depth of nested lists and the
//! length of a string are all capped, and a syntax error says on which line it is.

use std::collections::HashMap;

use crate::error::{Error, Result};

/// Most entities one file may hold.
pub const MAX_ENTITIES: usize = 5_000_000;
/// Deepest nesting of lists and typed values.
const MAX_DEPTH: usize = 64;
/// Longest string or list accepted.
const MAX_STRING: usize = 1 << 20;
const MAX_LIST: usize = 5_000_000;

/// A parameter value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `$`: not given.
    Null,
    /// `*`: derived from elsewhere.
    Derived,
    Int(i64),
    Real(f64),
    Str(String),
    /// `.NAME.`, upper case.
    Enum(String),
    Ref(u64),
    List(Vec<Value>),
    /// `IFCLENGTHMEASURE(0.5)`.
    Typed(String, Vec<Value>),
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Real(r) if r.is_finite() => Some(*r),
            Value::Int(i) => Some(*i as f64),
            Value::Typed(_, v) if v.len() == 1 => v.first()?.as_f64(),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_ref(&self) -> Option<u64> {
        match self {
            Value::Ref(r) => Some(*r),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    pub fn as_enum(&self) -> Option<&str> {
        match self {
            Value::Enum(e) => Some(e),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: u64,
    /// Upper case, as `IFCWALL`.
    pub name: String,
    pub args: Vec<Value>,
}

impl Entity {
    pub fn arg(&self, i: usize) -> &Value {
        self.args.get(i).unwrap_or(&Value::Null)
    }
}

/// A parsed file.
#[derive(Debug, Default)]
pub struct StepFile {
    entities: HashMap<u64, Entity>,
    /// Entity ids in file order.
    pub order: Vec<u64>,
    /// The `FILE_SCHEMA` names, such as `IFC4`.
    pub schemas: Vec<String>,
    /// Entities that could not be understood (complex instances), reported to the caller.
    pub skipped: usize,
}

impl StepFile {
    pub fn get(&self, id: u64) -> Option<&Entity> {
        self.entities.get(&id)
    }

    /// The entity a reference value points at.
    pub fn target(&self, v: &Value) -> Option<&Entity> {
        self.get(v.as_ref()?)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.order.iter().filter_map(|id| self.entities.get(id))
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn line(&self) -> usize {
        1 + self.b.iter().take(self.i).filter(|c| **c == b'\n').count()
    }

    fn err(&self, msg: &str) -> Error {
        Error::Format(format!("line {}: {msg}", self.line()))
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    /// Skip white space and `/* … */` comments.
    fn skip(&mut self) -> Result<()> {
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_whitespace() => self.i += 1,
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'*') => {
                    let rest = self.b.get(self.i + 2..).unwrap_or(&[]);
                    let end = rest.windows(2).position(|w| w == b"*/").ok_or_else(|| self.err("a comment is never closed"))?;
                    self.i += 2 + end + 2;
                }
                _ => return Ok(()),
            }
        }
    }

    fn eat(&mut self, c: u8) -> Result<()> {
        self.skip()?;
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected `{}`", c as char)))
        }
    }

    fn word(&mut self) -> &'a str {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            self.i += 1;
        }
        std::str::from_utf8(self.b.get(start..self.i).unwrap_or(&[])).unwrap_or("")
    }

    fn string(&mut self) -> Result<String> {
        // Opening quote already consumed.
        let mut out: Vec<u8> = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.err("a string is never closed")),
                Some(b'\'') => {
                    self.i += 1;
                    if self.peek() == Some(b'\'') {
                        out.push(b'\'');
                        self.i += 1;
                    } else {
                        break;
                    }
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
            if out.len() > MAX_STRING {
                return Err(self.err("a string is too long"));
            }
        }
        Ok(decode_escapes(&String::from_utf8_lossy(&out)))
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E')) {
            self.i += 1;
        }
        let text = std::str::from_utf8(self.b.get(start..self.i).unwrap_or(&[])).unwrap_or("");
        if text.contains(['.', 'e', 'E']) {
            let v: f64 = text.parse().map_err(|_| self.err(&format!("`{text}` is not a number")))?;
            if v.is_finite() { Ok(Value::Real(v)) } else { Err(self.err("a number is not finite")) }
        } else {
            text.parse::<i64>().map(Value::Int).map_err(|_| self.err(&format!("`{text}` is not a whole number")))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(self.err("lists are nested too deeply"));
        }
        self.skip()?;
        match self.peek().ok_or_else(|| self.err("the file ends inside a value"))? {
            b'$' => {
                self.i += 1;
                Ok(Value::Null)
            }
            b'*' => {
                self.i += 1;
                Ok(Value::Derived)
            }
            b'\'' => {
                self.i += 1;
                Ok(Value::Str(self.string()?))
            }
            b'#' => {
                self.i += 1;
                let n = self.word();
                n.parse::<u64>().map(Value::Ref).map_err(|_| self.err("a reference needs a number after `#`"))
            }
            b'.' if self.b.get(self.i + 1).is_some_and(|c| c.is_ascii_alphabetic()) => {
                self.i += 1;
                let w = self.word().to_ascii_uppercase();
                self.eat(b'.')?;
                Ok(Value::Enum(w))
            }
            b'"' => {
                // A binary value: not used by what Forja reads.
                self.i += 1;
                while self.peek().is_some_and(|c| c != b'"') {
                    self.i += 1;
                }
                self.eat(b'"')?;
                Ok(Value::Null)
            }
            b'(' => {
                self.i += 1;
                Ok(Value::List(self.list(depth + 1)?))
            }
            c if c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.') => self.number(),
            c if c.is_ascii_alphabetic() => {
                let name = self.word().to_ascii_uppercase();
                self.skip()?;
                if self.peek() == Some(b'(') {
                    self.i += 1;
                    Ok(Value::Typed(name, self.list(depth + 1)?))
                } else {
                    Err(self.err(&format!("`{name}` has no parameters")))
                }
            }
            c => Err(self.err(&format!("unexpected `{}`", c as char))),
        }
    }

    /// The values up to the closing parenthesis (the opening one is already read).
    fn list(&mut self, depth: usize) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        self.skip()?;
        if self.peek() == Some(b')') {
            self.i += 1;
            return Ok(out);
        }
        loop {
            out.push(self.value(depth)?);
            if out.len() > MAX_LIST {
                return Err(self.err("a list is too long"));
            }
            self.skip()?;
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    return Ok(out);
                }
                _ => return Err(self.err("expected `,` or `)`")),
            }
        }
    }
}

/// STEP text escapes: `\X2\00E9\X0\` (UTF-16 code units) and `\X\E9` (one Latin-1 byte).
fn decode_escapes(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        if let Some(body) = after.strip_prefix("\\X2\\") {
            if let Some(end) = body.find("\\X0\\") {
                let hex = &body[..end];
                let units: Vec<u16> =
                    hex.as_bytes().chunks(4).filter_map(|c| std::str::from_utf8(c).ok().and_then(|t| u16::from_str_radix(t, 16).ok())).collect();
                out.extend(char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')));
                rest = &body[end + 4..];
                continue;
            }
        } else if let Some(body) = after.strip_prefix("\\X\\") {
            if let Some(hex) = body.get(..2)
                && let Ok(b) = u8::from_str_radix(hex, 16)
            {
                out.push(char::from(b));
                rest = &body[2..];
                continue;
            }
        } else if let Some(tail) = after.strip_prefix("\\\\") {
            out.push('\\');
            rest = tail;
            continue;
        }
        out.push('\\');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

/// Parse a STEP physical file.
pub fn parse(text: &str) -> Result<StepFile> {
    let mut lx = Lexer { b: text.as_bytes(), i: 0 };
    let mut file = StepFile::default();
    lx.skip()?;
    if !text.trim_start().to_ascii_uppercase().starts_with("ISO-10303-21") {
        return Err(Error::Format("this is not a STEP file (it does not start with ISO-10303-21)".into()));
    }
    // Header: find FILE_SCHEMA, then DATA;
    let upper_head: String = text.chars().take(1 << 16).collect::<String>().to_ascii_uppercase();
    if let Some(at) = upper_head.find("FILE_SCHEMA") {
        let tail = &upper_head[at..];
        if let Some(end) = tail.find(';') {
            file.schemas = tail[..end].split('\'').skip(1).step_by(2).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        }
    }
    let data = find_data(text).ok_or_else(|| Error::Format("the file has no DATA section".into()))?;
    lx.i = data;
    loop {
        lx.skip()?;
        match lx.peek() {
            None => return Err(lx.err("the file ends before ENDSEC;")),
            Some(b'#') => {
                lx.i += 1;
                let id: u64 = lx.word().parse().map_err(|_| lx.err("an entity needs a number after `#`"))?;
                lx.eat(b'=')?;
                lx.skip()?;
                if lx.peek() == Some(b'(') {
                    // A complex instance (several types at once): none of the entities Forja reads.
                    skip_balanced(&mut lx)?;
                    lx.eat(b';')?;
                    file.skipped += 1;
                    continue;
                }
                let name = lx.word().to_ascii_uppercase();
                if name.is_empty() {
                    return Err(lx.err("an entity needs a type name"));
                }
                lx.eat(b'(')?;
                let args = lx.list(1)?;
                lx.eat(b';')?;
                if file.entities.len() >= MAX_ENTITIES {
                    return Err(Error::TooLarge { what: "the file's entity count", got: file.entities.len() + 1, limit: MAX_ENTITIES });
                }
                file.order.push(id);
                file.entities.insert(id, Entity { id, name, args });
            }
            Some(_) => {
                let w = lx.word().to_ascii_uppercase();
                if w == "ENDSEC" {
                    return Ok(file);
                }
                return Err(lx.err("expected an entity (`#12=…;`) or ENDSEC;"));
            }
        }
    }
}

fn skip_balanced(lx: &mut Lexer<'_>) -> Result<()> {
    let mut depth = 0usize;
    let mut in_string = false;
    while let Some(c) = lx.peek() {
        lx.i += 1;
        match c {
            b'\'' => in_string = !in_string,
            b'(' if !in_string => depth += 1,
            b')' if !in_string => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
    Err(lx.err("the file ends inside an entity"))
}

/// Byte offset just after `DATA;`.
fn find_data(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i..i + 4].eq_ignore_ascii_case(b"DATA") && (i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'_') {
            let mut j = i + 4;
            while b.get(j).is_some_and(u8::is_ascii_whitespace) {
                j += 1;
            }
            if b.get(j) == Some(&b';') {
                return Some(j + 1);
            }
        }
        i += 1;
    }
    None
}

/// A string as STEP text: quotes doubled and every non-ASCII character escaped.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    let mut wide: Vec<u16> = Vec::new();
    let flush = |out: &mut String, wide: &mut Vec<u16>| {
        if !wide.is_empty() {
            out.push_str("\\X2\\");
            for u in wide.iter() {
                out.push_str(&format!("{u:04X}"));
            }
            out.push_str("\\X0\\");
            wide.clear();
        }
    };
    for c in s.chars() {
        if c.is_ascii() && !c.is_ascii_control() {
            flush(&mut out, &mut wide);
            match c {
                '\'' => out.push_str("''"),
                '\\' => out.push_str("\\\\"),
                _ => out.push(c),
            }
        } else if !c.is_ascii_control() {
            let mut buf = [0u16; 2];
            wide.extend_from_slice(c.encode_utf16(&mut buf));
        }
    }
    flush(&mut out, &mut wide);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n/* c */\n#1=IFCCARTESIANPOINT((0.,1.5E-1,-2.));\n#2=IFCWALL('g',$,'It''s',*,#1,.STANDARD.,IFCLABEL('a'),12);\nENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn parses_entities_and_values() {
        let f = parse(SAMPLE).unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f.schemas, vec!["IFC4"]);
        let p = f.get(1).unwrap();
        assert_eq!(p.name, "IFCCARTESIANPOINT");
        let coords: Vec<f64> = p.arg(0).as_list().unwrap().iter().filter_map(Value::as_f64).collect();
        assert_eq!(coords, vec![0.0, 0.15, -2.0]);
        let w = f.get(2).unwrap();
        assert_eq!(w.arg(2).as_str(), Some("It's"));
        assert_eq!(w.arg(3), &Value::Derived);
        assert_eq!(w.arg(4).as_ref(), Some(1));
        assert_eq!(w.arg(5).as_enum(), Some("STANDARD"));
        assert_eq!(w.arg(6).as_f64(), None);
        assert_eq!(w.arg(7), &Value::Int(12));
        assert_eq!(f.order, vec![1, 2]);
    }

    #[test]
    fn escapes_round_trip() {
        for s in ["plain", "it's", "back\\slash", "Ñandú — 壁", "😀 emoji"] {
            let text = format!("ISO-10303-21;\nDATA;\n#1=X('{}');\nENDSEC;\n", escape(s));
            assert_eq!(parse(&text).unwrap().get(1).unwrap().arg(0).as_str(), Some(s), "{s}");
        }
        assert_eq!(decode_escapes("caf\\X\\E9"), "café");
    }

    #[test]
    fn malformed_files_say_where() {
        assert!(parse("not a step file").is_err());
        assert!(parse("ISO-10303-21;\nHEADER;ENDSEC;").is_err());
        let e = parse("ISO-10303-21;\nDATA;\n#1=X(1,\n#2=Y(;\nENDSEC;").unwrap_err().to_string();
        assert!(e.starts_with("line "), "{e}");
        assert!(parse("ISO-10303-21;\nDATA;\n#1=X('open);\nENDSEC;").is_err());
        assert!(parse("ISO-10303-21;\nDATA;\n#1=X(1);\n").is_err());
    }

    #[test]
    fn nesting_and_sizes_are_capped() {
        let deep = format!("ISO-10303-21;\nDATA;\n#1=X({}{});\nENDSEC;", "(".repeat(200), ")".repeat(200));
        assert!(parse(&deep).is_err());
        let ok = format!("ISO-10303-21;\nDATA;\n#1=X({}{});\nENDSEC;", "(".repeat(30), ")".repeat(30));
        assert!(parse(&ok).is_ok());
    }

    #[test]
    fn complex_instances_are_counted_not_fatal() {
        let f = parse("ISO-10303-21;\nDATA;\n#1=(A(1)B('x'));\n#2=C();\nENDSEC;").unwrap();
        assert_eq!((f.len(), f.skipped), (1, 1));
    }

    #[test]
    fn garbage_never_panics() {
        for t in [
            "",
            "ISO-10303-21;",
            "ISO-10303-21;DATA;#",
            "ISO-10303-21;DATA;#1=",
            "ISO-10303-21;DATA;#1=X(.",
            "ISO-10303-21;DATA;#1=X(1e999);ENDSEC;",
            "ISO-10303-21;DATA;#1=X(#);ENDSEC;",
        ] {
            let _ = parse(t);
        }
    }
}
