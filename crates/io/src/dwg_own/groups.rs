//! A list of DXF groups under construction, with the value type each code has.

use nodalia_dxf::{Kind, Tag, Value, kind_of};

/// The groups of a drawing, in file order.
#[derive(Default)]
pub(super) struct Groups(pub(super) Vec<Tag>);

/// A handle as DXF writes it.
pub(super) fn hex(h: u64) -> String {
    format!("{h:X}")
}

/// The index colour closest to a true one.
pub(super) fn closest(rgb: u32) -> u8 {
    forja_color::nearest_aci(forja_color::Rgb::from_u32(rgb))
}

/// Line breaks as paragraph breaks, which is what the bridge makes of them in the texts that have
/// them.
pub(super) fn paragraphs(s: &str) -> String {
    s.replace("\r\n", "\\P").replace(['\n', '\r'], "\\P")
}

/// Text on one line, as DXF has it: control characters as a caret and a letter, and so a caret
/// of the text as a caret and a space.
fn one_line(s: &str) -> String {
    if !s.contains(|c: char| c == '^' || c.is_ascii_control()) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match u8::try_from(c) {
            Ok(b'^') => out.push_str("^ "),
            Ok(b) if b < 0x20 => out.extend(['^', char::from(b + 0x40)]),
            _ => out.push(c),
        }
    }
    out
}

impl Groups {
    /// Text.
    pub(super) fn s(&mut self, code: i32, v: impl AsRef<str>) {
        self.0.push(Tag::s(code, one_line(v.as_ref())));
    }

    /// A number: whole or real, as the code has it.
    pub(super) fn n(&mut self, code: i32, v: f64) {
        self.0.push(Tag::f(code, v));
    }

    /// An integer, or a flag where the code has one.
    pub(super) fn i(&mut self, code: i32, v: impl Into<i64>) {
        let v = v.into();
        self.0.push(if matches!(kind_of(code), Kind::Bool) { Tag::new(code, Value::Bool(v != 0)) } else { Tag::i(code, v) });
    }

    /// A flag.
    pub(super) fn b(&mut self, code: i32, v: bool) {
        self.i(code, i64::from(v));
    }

    /// A handle; the null one as `0`.
    pub(super) fn h(&mut self, code: i32, v: Option<u64>) {
        // DXF handles are strings of hex digits. A binary chunk would pad an
        // odd digit count with a trailing zero, changing the reference.
        self.0.push(Tag::s(code, hex(v.unwrap_or(0))));
    }

    /// A handle, when there is one.
    pub(super) fn link(&mut self, code: i32, v: Option<u64>) {
        if v.is_some() {
            self.h(code, v);
        }
    }

    /// An angle in radians, in degrees.
    pub(super) fn deg(&mut self, code: i32, v: f64) {
        self.n(code, v.to_degrees());
    }

    /// A point.
    pub(super) fn p(&mut self, code: i32, [x, y, z]: [f64; 3]) {
        self.p2(code, [x, y]);
        self.n(code + 20, z);
    }

    /// A point in a plane.
    pub(super) fn p2(&mut self, code: i32, [x, y]: [f64; 2]) {
        self.n(code, x);
        self.n(code + 10, y);
    }

    /// An extrusion direction, which DXF leaves out when it is the Z axis.
    pub(super) fn normal(&mut self, v: [f64; 3]) {
        if v != [0.0, 0.0, 1.0] {
            self.p(210, v);
        }
    }

    /// A real, left out when it is the default.
    pub(super) fn unless(&mut self, code: i32, v: f64, default: f64) {
        if v != default {
            self.n(code, v);
        }
    }

    /// A subclass marker.
    pub(super) fn class(&mut self, name: &str) {
        self.s(100, name);
    }
}

#[cfg(test)]
mod tests {
    use super::Groups;
    use nodalia_dxf::{Tag, parse, write_ascii, write_binary};

    #[test]
    fn dxf_keeps_handles_with_an_odd_number_of_digits() {
        let mut g = Groups::default();
        g.h(5, Some(0x241));
        g.h(330, None);
        g.link(340, Some(0xD06));
        g.h(1005, Some(0xFF));
        let expected = [Tag::s(5, "241"), Tag::s(330, "0"), Tag::s(340, "D06"), Tag::s(1005, "FF")];
        for bytes in [write_ascii(&g.0).into_bytes(), write_binary(&g.0, true)] {
            assert_eq!(parse(&bytes).unwrap(), expected);
        }
    }
}
