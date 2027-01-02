// SPDX-License-Identifier: MIT OR Apache-2.0
//! Write pre-2013 DXF modeler text from inline binary bodies. Each record
//! gives boolean tags their spelling and specifies reference types.
use std::fmt::Write;

use super::BinaryModeler;
use crate::version::Version;

const ATTR: &str = "persubent-acadSolidHistory-attrib";
const END: &str = "End-of-ACIS-data";
const MAX_RECORDS: usize = 65_532;
const MAX_TEXT: usize = 8 * 1024 * 1024;

impl BinaryModeler {
    /// Complete DXF modeler lines, including CRLF, for a verified planar
    /// solid or region. Other bodies remain available in their original form.
    pub fn sat_text(&self, version: Version) -> Option<String> {
        convert(&self.sab, version)
    }
}

struct Input<'a> {
    bytes: &'a [u8],
}

impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.bytes.split_at_checked(n)?;
        self.bytes = rest;
        Some(part)
    }

    fn byte(&mut self) -> Option<u8> {
        let (v, rest) = self.bytes.split_first()?;
        self.bytes = rest;
        Some(*v)
    }

    fn tag(&mut self, code: u8) -> Option<()> {
        (self.byte()? == code).then_some(())
    }

    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn number(&mut self) -> Option<String> {
        let v = f64::from_le_bytes(self.take(8)?.try_into().ok()?);
        if !v.is_finite() {
            return None;
        }
        if v != 0.0 && !(1e-4..1e16).contains(&v.abs()) {
            let decimal = format!("{v:e}");
            let (significand, exponent) = decimal.split_once('e')?;
            let exp = exponent.parse::<i32>().ok()?;
            return Some(format!("{significand}e{exp:+04}"));
        }
        Some(v.to_string())
    }

    fn string(&mut self) -> Option<&'a str> {
        let n = usize::from(self.byte()?);
        let s = self.take(n)?;
        if s.is_empty() || !s.iter().all(|b| b.is_ascii_alphanumeric() || b" .-:/_".contains(b)) {
            return None;
        }
        std::str::from_utf8(s).ok()
    }

    fn name(&mut self) -> Option<String> {
        let mut name = String::new();
        for _ in 0..4 {
            let t = self.byte()?;
            name.push_str(self.string()?);
            match t {
                13 => return Some(name),
                14 => name.push('-'),
                _ => return None,
            }
        }
        None
    }
}

// Emit new text in the DXF modeler alphabet (Open Design specification
// 20.4.41). Groups::s escapes caret characters later, so count them here.
fn line(out: &mut String, s: &str) -> Option<()> {
    if s.len() + s.matches('A').count() > 255 || out.len() + s.len() + 2 > MAX_TEXT {
        return None;
    }
    for ch in s.bytes() {
        let byte = match ch {
            b' ' => b' ',
            b'!'..=b'~' => 0x9f - ch,
            _ => return None,
        };
        out.push(char::from(byte));
    }
    out.push_str("\r\n");
    Some(())
}

struct Writer<'a> {
    input: Input<'a>,
    row: String,
    refs: Vec<(usize, &'static str)>,
}

impl Writer<'_> {
    fn word(&mut self, s: &str) {
        self.row.push(' ');
        self.row.push_str(s);
    }

    fn integer(&mut self) -> Option<()> {
        self.input.tag(4)?;
        write!(self.row, " {}", self.input.int()?).ok()
    }

    fn quoted(&mut self) -> Option<()> {
        self.input.tag(7)?;
        let s = self.input.string()?;
        write!(self.row, " @{} {s}", s.len()).ok()
    }

    fn vector(&mut self, tag: u8) -> Option<()> {
        self.input.tag(tag)?;
        for _ in 0..if tag == 6 { 1 } else { 3 } {
            let v = self.input.number()?;
            self.word(&v);
        }
        Some(())
    }

    fn reference(&mut self, target: &'static str, nullable: bool) -> Option<()> {
        self.input.tag(12)?;
        let n = self.input.int()?;
        if n == -1 && nullable {
            self.word("$-1");
            return Some(());
        }
        if target.is_empty() {
            return None;
        }
        self.refs.push((usize::try_from(n).ok()?, target));
        self.row.push_str(" $");
        write!(self.row, "{n}").ok()
    }

    fn links(&mut self, targets: &[&'static str]) -> Option<()> {
        for &target in targets {
            self.reference(target, target.is_empty())?;
        }
        Some(())
    }

    fn sense(&mut self) -> Option<()> {
        let direction = match self.input.byte()? {
            10 => "reversed",
            11 => "forward",
            _ => return None,
        };
        self.word(direction);
        Some(())
    }

    fn record(&mut self, name: &str, version: Version) -> Option<()> {
        self.row.clear();
        self.row.push_str(name);
        let attributed = matches!(name, "face" | "edge" | "vertex");
        self.reference(if attributed { ATTR } else { "" }, true)?;
        self.integer()?;
        match name {
            "asmheader" => self.quoted()?,
            "body" => self.links(&["", "lump", "", "transform"])?,
            "lump" => self.links(&["", "", "shell", "body"])?,
            "shell" => self.links(&["", "", "", "face", "", "lump"])?,
            "loop" => self.links(&["", "", "coedge", "face"])?,
            "face" => self.face()?,
            "transform" => {
                for _ in 0..4 {
                    self.vector(20)?;
                }
                self.vector(6)?;
                for flag in ["no_rotate", "no_reflect", "no_shear"] {
                    self.input.tag(11)?;
                    self.word(flag);
                }
            }
            ATTR => {
                self.links(&["", "", "owner"])?;
                for _ in 0..4 {
                    self.integer()?;
                }
            }
            "coedge" => {
                self.links(&["", "coedge", "coedge"])?;
                self.reference("coedge", true)?;
                self.links(&["edge"])?;
                self.sense()?;
                self.links(&["loop", ""])?;
            }
            "edge" => self.edge()?,
            "vertex" => {
                self.links(&["", "edge"])?;
                if version >= Version::R2007 {
                    self.integer()?;
                }
                self.links(&["point"])?;
            }
            "point" | "plane-surface" | "straight-curve" => self.geometry(name)?,
            _ => return None,
        }
        self.word("#");
        self.input.tag(17)
    }

    fn face(&mut self) -> Option<()> {
        self.links(&[""])?;
        self.reference("face", true)?;
        self.links(&["loop", "shell", "", "plane-surface"])?;
        self.sense()?;
        match self.input.byte()? {
            11 => self.word("single"),
            10 => {
                self.input.tag(11)?;
                self.word("double out");
            }
            _ => return None,
        }
        Some(())
    }

    fn edge(&mut self) -> Option<()> {
        self.links(&["", "vertex"])?;
        self.vector(6)?;
        self.links(&["vertex"])?;
        self.vector(6)?;
        self.links(&["coedge", "straight-curve"])?;
        self.sense()?;
        self.quoted()
    }

    fn geometry(&mut self, name: &str) -> Option<()> {
        self.links(&[""])?;
        self.vector(19)?;
        if name == "point" {
            return Some(());
        }
        self.vector(20)?;
        if name == "plane-surface" {
            self.vector(20)?;
            for flag in ["forward_v", "I", "I", "I", "I"] {
                self.input.tag(11)?;
                self.word(flag);
            }
        } else {
            for _ in 0..2 {
                match self.input.byte()? {
                    10 => {
                        self.word("F");
                        self.vector(6)?;
                    }
                    11 => self.word("I"),
                    _ => return None,
                }
            }
        }
        Some(())
    }
}

fn header(input: &mut Input<'_>, version: Version) -> Option<(i32, String)> {
    let (revision, flags) = match version {
        Version::R2004 => (20800, 0),
        Version::R2007 => (21200, 26),
        Version::R2010 => (21500, 24),
        _ => return None,
    };
    if input.take(15)? != b"ACIS BinaryFile" || [input.int()?, input.int()?, input.int()?, input.int()?] != [revision, 0, 2, flags] {
        return None;
    }
    let mut meta = Vec::new();
    for _ in 0..3 {
        input.tag(7)?;
        let s = input.string()?;
        meta.push(format!("{} {s}", s.len()));
    }
    let mut units = Vec::new();
    for _ in 0..3 {
        input.tag(6)?;
        units.push(input.number()?);
    }
    let mut out = String::new();
    line(&mut out, &meta.join(" "))?;
    line(&mut out, &units.join(" "))?;
    Some((revision, out))
}

fn convert(bytes: &[u8], version: Version) -> Option<String> {
    let mut input = Input { bytes };
    let (revision, mut out) = header(&mut input, version)?;
    let mut w = Writer { input, row: String::new(), refs: Vec::new() };
    let mut names = Vec::new();
    loop {
        let name = w.input.name()?;
        if name == END {
            break;
        }
        if names.len() >= MAX_RECORDS || (matches!(name.as_str(), "asmheader" | "body") && names.len() >= 2) {
            return None;
        }
        w.record(&name, version)?;
        line(&mut out, &w.row)?;
        names.push(name);
    }
    if !w.input.bytes.is_empty() || !matches!(names.as_slice(), [a, b, ..] if a == "asmheader" && b == "body") {
        return None;
    }
    for (index, expected) in w.refs {
        let actual = names.get(index)?.as_str();
        if expected == "owner" {
            if !matches!(actual, "vertex" | "edge" | "face") {
                return None;
            }
        } else if actual != expected {
            return None;
        }
    }
    line(&mut out, END)?;
    let mut result = String::new();
    line(&mut result, &format!("{revision} {} 2 0", names.len()))?;
    if result.len() + out.len() > MAX_TEXT {
        return None;
    }
    result.push_str(&out);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Sample(Vec<u8>);

    impl Sample {
        fn word(&mut self, tag: u8, value: &str) {
            self.0.extend([tag, value.len() as u8]);
            self.0.extend(value.bytes());
        }

        fn integer(&mut self, tag: u8, value: i32) {
            self.0.push(tag);
            self.0.extend(value.to_le_bytes());
        }

        fn links(&mut self, targets: &[i32]) {
            for &t in targets {
                self.integer(12, t);
            }
        }

        fn values(&mut self, tag: u8, numbers: &[f64]) {
            self.0.push(tag);
            for &v in numbers {
                self.0.extend(v.to_le_bytes());
            }
        }

        fn record(&mut self, name: &str, refs: &[i32]) {
            if name != "asmheader" {
                self.0.push(17);
            }
            if let Some((prefix, last)) = name.split_once('-') {
                self.word(14, prefix);
                self.word(13, last);
            } else {
                self.word(13, name);
            }
            self.links(&[-1]);
            self.integer(4, -1);
            self.links(refs);
        }
    }

    fn triangle(version: Version, target: i32) -> Vec<u8> {
        let (revision, flags) = match version {
            Version::R2004 => (20800i32, 0),
            Version::R2007 => (21200, 26),
            _ => (21500, 24),
        };
        let mut s = Sample(b"ACIS BinaryFile".to_vec());
        for v in [revision, 0, 2, flags] {
            s.0.extend(v.to_le_bytes());
        }
        for word in ["Forja", "Model", "Jan 2"] {
            s.word(7, word);
        }
        for v in [1.0, 1e-6, 1e-10] {
            s.values(6, &[v]);
        }
        let x = [1.0, 0.0, 0.0];
        let y = [0.0, 1.0, 0.0];
        let z = [0.0, 0.0, 1.0];
        let origin = [0.0; 3];
        s.record("asmheader", &[]);
        s.word(7, "1.0");
        s.record("body", &[-1, target, -1, 3]);
        s.record("lump", &[-1, -1, 4, 1]);
        s.record("transform", &[]);
        for v in [x, y, z, origin] {
            s.values(20, &v);
        }
        s.values(6, &[1.0]);
        s.0.extend([11; 3]);
        s.record("shell", &[-1, -1, -1, 5, -1, 2]);
        s.record("face", &[-1, -1, 7, 4, -1, 6]);
        s.0.extend([11, 10, 11]);
        s.record("plane-surface", &[-1]);
        s.values(19, &origin);
        s.values(20, &z);
        s.values(20, &x);
        s.0.extend([11; 5]);
        s.record("loop", &[-1, -1, 8, 5]);
        for i in 0..3 {
            s.record("coedge", &[-1, 8 + (i + 1) % 3, 8 + (i + 2) % 3, -1, 11 + i]);
            s.0.push(11);
            s.links(&[7, -1]);
        }
        for i in 0..3 {
            s.record("edge", &[-1, 14 + i]);
            s.values(6, &[0.0]);
            s.links(&[14 + (i + 1) % 3]);
            s.values(6, &[if i == 1 { 2.0_f64.sqrt() } else { 1.0 }]);
            s.links(&[8 + i, 20 + i]);
            s.0.push(11);
            s.word(7, "unknown");
        }
        for i in 0..3 {
            s.record("vertex", &[-1, 11 + i]);
            if version != Version::R2004 {
                s.integer(4, 0);
            }
            s.links(&[17 + i]);
        }
        for p in [origin, x, y] {
            s.record("point", &[-1]);
            s.values(19, &p);
        }
        let a = std::f64::consts::FRAC_1_SQRT_2;
        for (p, dir) in [(origin, x), (x, [-a, a, 0.0]), (y, [0.0, -1.0, 0.0])] {
            s.record("straight-curve", &[-1]);
            s.values(19, &p);
            s.values(20, &dir);
            s.0.extend([11, 11]);
        }
        s.0.extend(b"\x11\x0e\x03End\x0e\x02of\x0e\x04ACIS\x0d\x04data");
        s.0
    }

    #[test]
    fn inline_triangles_have_one_complete_line_per_record() {
        for version in [Version::R2004, Version::R2007, Version::R2010] {
            let bytes = triangle(version, 2);
            let text = convert(&bytes, version).unwrap();
            assert_eq!(text.lines().count(), 27);
            let mut expected = String::new();
            line(&mut expected, "face $-1 -1 $-1 $-1 $7 $4 $-1 $6 forward double out #").unwrap();
            assert!(text.contains(&expected));
            assert!(text.ends_with("\r\n"));
            assert!(convert(&bytes, Version::R2013).is_none());
        }
    }

    #[test]
    fn partial_bodies_unknown_fields_and_wrong_targets_never_become_text() {
        let v = Version::R2010;
        for target in [-2, -1, 0, 1, 3, 23, i32::MAX] {
            assert!(convert(&triangle(v, target), v).is_none());
        }
        let mut bytes = triangle(v, 2);
        for n in [0, 15, 30, 70, bytes.len() / 2, bytes.len() - 1] {
            assert!(convert(&bytes[..n], v).is_none());
        }
        bytes.push(17);
        assert!(convert(&bytes, v).is_none());
        bytes.pop();
        let marker = bytes.windows(4).position(|w| w == b"face").unwrap();
        bytes[marker] = b'X';
        assert!(convert(&bytes, v).is_none());
        assert!(Input { bytes: &f64::NAN.to_le_bytes() }.number().is_none());
        assert!(line(&mut String::new(), &"A".repeat(128)).is_none());
    }
}
