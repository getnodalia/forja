// SPDX-License-Identifier: MIT OR Apache-2.0
//! A small XML reader for exchange files: elements, attributes, text, CDATA, the five named
//! entities and numeric character references. It builds a tree with namespace prefixes
//! stripped, refuses a DOCTYPE with entity declarations (no entity expansion, so no
//! "billion laughs"), and caps the input size, the depth and the number of nodes.

use crate::error::{Error, Result};

/// Most bytes of XML read.
pub const MAX_BYTES: usize = 1 << 30;
/// Deepest element nesting.
pub const MAX_DEPTH: usize = 128;
/// Most elements in a document.
pub const MAX_NODES: usize = 20_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// The element's local name (any `prefix:` is dropped).
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    /// The text directly inside the element, with the text of its children left out.
    pub text: String,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }
}

/// Parse `src` into its root element.
pub fn parse(src: &str) -> Result<Node> {
    if src.len() > MAX_BYTES {
        return Err(Error::TooLarge { what: "the XML file", got: src.len(), limit: MAX_BYTES });
    }
    let mut p = Parser { s: src.as_bytes(), src, i: 0, nodes: 0 };
    p.skip_prolog()?;
    let root = p.element(0)?;
    p.skip_misc()?;
    if p.i < p.s.len() {
        return Err(p.err("there is content after the root element"));
    }
    Ok(root)
}

/// Escape text for an attribute value or element content.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
    nodes: usize,
}

impl Parser<'_> {
    fn err(&self, what: &str) -> Error {
        let upto = self.s.get(..self.i.min(self.s.len())).unwrap_or_default();
        let line = upto.iter().filter(|&&b| b == b'\n').count() + 1;
        Error::Format(format!("not valid XML (line {line}): {what}"))
    }

    fn starts(&self, pat: &str) -> bool {
        self.s.get(self.i..).is_some_and(|r| r.starts_with(pat.as_bytes()))
    }

    fn skip_ws(&mut self) {
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    /// Skip up to and including `end`.
    fn skip_to(&mut self, end: &str, what: &str) -> Result<()> {
        match self.src.get(self.i..).and_then(|r| r.find(end)) {
            Some(k) => {
                self.i += k + end.len();
                Ok(())
            }
            None => Err(self.err(&format!("{what} is never closed"))),
        }
    }

    fn skip_prolog(&mut self) -> Result<()> {
        if self.starts("\u{feff}") {
            self.i += 3;
        }
        loop {
            self.skip_ws();
            if self.starts("<?") {
                self.skip_to("?>", "a processing instruction")?;
            } else if self.starts("<!--") {
                self.skip_to("-->", "a comment")?;
            } else if self.starts("<!DOCTYPE") {
                self.doctype()?;
            } else {
                return Ok(());
            }
        }
    }

    fn skip_misc(&mut self) -> Result<()> {
        loop {
            self.skip_ws();
            if self.starts("<?") {
                self.skip_to("?>", "a processing instruction")?;
            } else if self.starts("<!--") {
                self.skip_to("-->", "a comment")?;
            } else {
                return Ok(());
            }
        }
    }

    fn doctype(&mut self) -> Result<()> {
        let start = self.i;
        let mut depth = 0usize;
        while let Some(&b) = self.s.get(self.i) {
            match b {
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b'>' if depth == 0 => {
                    let body = self.src.get(start..self.i).unwrap_or_default();
                    if body.contains("<!ENTITY") {
                        return Err(self.err("entity declarations are not accepted"));
                    }
                    self.i += 1;
                    return Ok(());
                }
                _ => {}
            }
            self.i += 1;
        }
        Err(self.err("the DOCTYPE is never closed"))
    }

    fn name(&mut self) -> Result<String> {
        let start = self.i;
        while self.s.get(self.i).is_some_and(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.') || b >= 0x80) {
            self.i += 1;
        }
        if self.i == start {
            return Err(self.err("a name was expected"));
        }
        Ok(self.src.get(start..self.i).unwrap_or_default().to_string())
    }

    fn element(&mut self, depth: usize) -> Result<Node> {
        if depth >= MAX_DEPTH {
            return Err(Error::TooLarge { what: "the XML nesting", got: depth, limit: MAX_DEPTH });
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(Error::TooLarge { what: "the number of XML elements", got: self.nodes, limit: MAX_NODES });
        }
        if self.s.get(self.i) != Some(&b'<') {
            return Err(self.err("an element was expected"));
        }
        self.i += 1;
        let full = self.name()?;
        let mut node = Node { name: local(&full).to_string(), ..Node::default() };
        loop {
            self.skip_ws();
            match self.s.get(self.i) {
                Some(b'/') => {
                    self.i += 1;
                    if self.s.get(self.i) != Some(&b'>') {
                        return Err(self.err("`>` expected after `/`"));
                    }
                    self.i += 1;
                    return Ok(node);
                }
                Some(b'>') => {
                    self.i += 1;
                    break;
                }
                Some(_) => {
                    let key = self.name()?;
                    self.skip_ws();
                    if self.s.get(self.i) != Some(&b'=') {
                        return Err(self.err(&format!("attribute {key} has no value")));
                    }
                    self.i += 1;
                    self.skip_ws();
                    let q = match self.s.get(self.i) {
                        Some(&q @ (b'"' | b'\'')) => q,
                        _ => return Err(self.err("an attribute value must be quoted")),
                    };
                    self.i += 1;
                    let start = self.i;
                    while self.s.get(self.i).is_some_and(|&b| b != q) {
                        self.i += 1;
                    }
                    if self.i >= self.s.len() {
                        return Err(self.err("an attribute value is never closed"));
                    }
                    let raw = self.src.get(start..self.i).unwrap_or_default();
                    self.i += 1;
                    let value = self.decode(raw)?;
                    if !key.starts_with("xmlns") {
                        node.attrs.push((local(&key).to_string(), value));
                    }
                }
                None => return Err(self.err("the file ends inside a tag")),
            }
        }
        loop {
            let start = self.i;
            while self.s.get(self.i).is_some_and(|&b| b != b'<') {
                self.i += 1;
            }
            let raw = self.src.get(start..self.i).unwrap_or_default();
            let t = self.decode(raw)?;
            node.text.push_str(&t);
            if self.i >= self.s.len() {
                return Err(self.err(&format!("element <{full}> is never closed")));
            }
            if self.starts("</") {
                self.i += 2;
                let close = self.name()?;
                self.skip_ws();
                if self.s.get(self.i) != Some(&b'>') {
                    return Err(self.err("`>` expected in a closing tag"));
                }
                self.i += 1;
                if close != full {
                    return Err(self.err(&format!("</{close}> closes <{full}>")));
                }
                node.text = node.text.trim().to_string();
                return Ok(node);
            } else if self.starts("<!--") {
                self.skip_to("-->", "a comment")?;
            } else if self.starts("<![CDATA[") {
                self.i += 9;
                let from = self.i;
                self.skip_to("]]>", "a CDATA section")?;
                node.text.push_str(self.src.get(from..self.i - 3).unwrap_or_default());
            } else if self.starts("<?") {
                self.skip_to("?>", "a processing instruction")?;
            } else {
                let child = self.element(depth + 1)?;
                node.children.push(child);
            }
        }
    }

    fn decode(&self, raw: &str) -> Result<String> {
        if !raw.contains('&') {
            return Ok(raw.to_string());
        }
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(k) = rest.find('&') {
            out.push_str(rest.get(..k).unwrap_or_default());
            let after = rest.get(k + 1..).unwrap_or_default();
            let Some(end) = after.find(';') else {
                return Err(self.err("an `&` is not part of a reference"));
            };
            let ent = after.get(..end).unwrap_or_default();
            match ent {
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "amp" => out.push('&'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ => {
                    let code = ent
                        .strip_prefix("#x")
                        .or_else(|| ent.strip_prefix("#X"))
                        .map(|h| u32::from_str_radix(h, 16))
                        .or_else(|| ent.strip_prefix('#').map(|d| d.parse::<u32>()));
                    match code.and_then(|c| c.ok()).and_then(char::from_u32) {
                        Some(c) => out.push(c),
                        None => return Err(self.err(&format!("unknown entity &{ent};"))),
                    }
                }
            }
            rest = after.get(end + 1..).unwrap_or_default();
        }
        out.push_str(rest);
        Ok(out)
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_elements_attributes_text_and_entities() {
        let n =
            parse("<?xml version=\"1.0\"?><!-- c --><a:r xmlns:a=\"u\" k='v&amp;w'><b>1 &lt; 2 &#65;&#x42;</b><c/><![CDATA[<raw>]]></a:r>").unwrap();
        assert_eq!(n.name, "r");
        assert_eq!(n.attr("k"), Some("v&w"));
        assert_eq!(n.attr("xmlns"), None);
        assert_eq!(n.child("b").unwrap().text, "1 < 2 AB");
        assert!(n.child("c").is_some());
        assert_eq!(n.text, "<raw>");
    }

    #[test]
    fn escape_round_trips() {
        let s = "a<b>&\"'";
        let n = parse(&format!("<x v=\"{}\">{}</x>", escape(s), escape(s))).unwrap();
        assert_eq!(n.attr("v"), Some(s));
        assert_eq!(n.text, s);
    }

    #[test]
    fn hostile_documents_are_errors() {
        for bad in [
            "",
            "text",
            "<a>",
            "<a></b>",
            "<a b=1/>",
            "<a b=\"1/>",
            "<a>&nope;</a>",
            "<a>&#xFFFFFFFF;</a>",
            "<a>& </a>",
            "<a/><b/>",
            "<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>",
            "<a><!-- never closed </a>",
            "<a><![CDATA[never closed</a>",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should not parse");
        }
        let deep = "<a>".repeat(MAX_DEPTH + 5);
        assert!(matches!(parse(&deep), Err(Error::TooLarge { .. })));
    }

    #[test]
    fn multibyte_text_is_kept_whole() {
        let n = parse("<a nombre=\"Ágora ñ\">día — 日本語</a>").unwrap();
        assert_eq!(n.attr("nombre"), Some("Ágora ñ"));
        assert_eq!(n.text, "día — 日本語");
    }
}
