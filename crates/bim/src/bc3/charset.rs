// SPDX-License-Identifier: MIT OR Apache-2.0
//! The character sets a FIEBDC-3 file declares (`~V`, field 5): 850 when empty, 437, and ANSI
//! (Windows-1252). A file whose bytes are valid UTF-8 with accented letters is read as UTF-8
//! whatever it declares, because that is what the exporters that ignore the standard write.

/// A declared character set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Cp850,
    Cp437,
    Ansi,
}

// Invert just the Latin-1 range of Foundation's DOS tables at compile time.
// Zero means absent. Walk backwards so the first byte wins if a glyph repeats.
const fn latin_bytes(page: &[char; 128]) -> [u8; 128] {
    let mut bytes = [0; 128];
    let mut i = page.len();
    while i > 0 {
        i -= 1;
        let scalar = page[i] as usize;
        if scalar >= 128 && scalar < 256 {
            bytes[scalar - 128] = (i + 128) as u8;
        }
    }
    bytes
}

const LATIN_437: [u8; 128] = latin_bytes(&nodalia_codepage::dos::DOS437);
const LATIN_850: [u8; 128] = latin_bytes(&nodalia_codepage::dos::DOS850);

impl Charset {
    /// The set named in `~V`; an empty or unknown name is 850, as the standard says.
    pub fn parse(name: &str) -> Charset {
        match name.trim().to_ascii_uppercase().as_str() {
            "437" => Charset::Cp437,
            "ANSI" | "1252" | "WINDOWS-1252" => Charset::Ansi,
            _ => Charset::Cp850,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Charset::Cp850 => "850",
            Charset::Cp437 => "437",
            Charset::Ansi => "ANSI",
        }
    }

    fn page(self) -> u16 {
        match self {
            Charset::Cp850 => 850,
            Charset::Cp437 => 437,
            Charset::Ansi => 1252,
        }
    }

    fn char_of(self, b: u8) -> char {
        // BC3 historically displays a replacement for the five unassigned ANSI
        // bytes. Other consumers of the shared table use their C1 control codes.
        if self == Charset::Ansi && matches!(b, 0x81 | 0x8D | 0x8F | 0x90 | 0x9D) {
            return char::REPLACEMENT_CHARACTER;
        }
        nodalia_codepage::code_page_byte(self.page(), b)
    }

    pub fn decode(self, bytes: &[u8]) -> String {
        if self == Charset::Ansi { bytes.iter().map(|&b| self.char_of(b)).collect() } else { nodalia_codepage::decode(self.page(), bytes) }
    }

    /// The byte of `c`, or `None` when the set has no such letter.
    pub fn byte_of(self, c: char) -> Option<u8> {
        if c.is_ascii() {
            return Some(c as u8);
        }
        if let Ok(b) = u8::try_from(u32::from(c)) {
            if self == Charset::Ansi && b >= 0xA0 {
                return Some(b);
            }
            let table = match self {
                Charset::Cp437 => &LATIN_437,
                Charset::Cp850 => &LATIN_850,
                Charset::Ansi => return None,
            };
            return table.get(usize::from(b - 128)).copied().filter(|&v| v != 0);
        }
        let page = match self {
            Charset::Cp437 => &nodalia_codepage::dos::DOS437,
            Charset::Cp850 => &nodalia_codepage::dos::DOS850,
            Charset::Ansi => return (0x80..=0x9F).find(|b| self.char_of(*b) == c),
        };
        page.iter().position(|&glyph| glyph == c).map(|i| (128 + i) as u8)
    }
}

/// Text from the file's bytes: UTF-8 when it is (and has a non-ASCII letter), else `declared`.
/// The second value says UTF-8 was used.
pub fn decode(bytes: &[u8], declared: Charset) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(s) if !s.is_ascii() => (s.to_string(), true),
        _ => (declared.decode(bytes), false),
    }
}

/// The charset the `~V` record of `bytes` declares, read from its ASCII bytes.
pub fn declared(bytes: &[u8]) -> Charset {
    let head: String = bytes.iter().take(4096).map(|b| char::from(*b)).collect();
    let Some(v) = head.find("~V") else { return Charset::Cp850 };
    let rest = head.get(v..).unwrap_or_default();
    let record = rest.get(1..).and_then(|r| r.find('~').map(|e| rest.get(..e + 1).unwrap_or(rest))).unwrap_or(rest);
    Charset::parse(record.split('|').nth(5).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_budget_bytes_keep_text_controls_and_ansi_holes() {
        let bytes: Vec<u8> = (0..=255).collect();
        for set in [Charset::Cp437, Charset::Cp850, Charset::Ansi] {
            let text = set.decode(&bytes);
            assert_eq!(text.chars().count(), 256);
            for (&b, c) in bytes.iter().zip(text.chars()) {
                if b.is_ascii() {
                    assert_eq!(c, char::from(b));
                }
                if set == Charset::Ansi && [0x81, 0x8D, 0x8F, 0x90, 0x9D].contains(&b) {
                    assert_eq!(c, char::REPLACEMENT_CHARACTER);
                } else {
                    assert_eq!(set.byte_of(c), Some(b), "{set:?} {b}");
                }
            }
        }
        assert_eq!(Charset::Cp437.decode(&[0x9B, 0xE0]), "¢α");
        assert_eq!(Charset::Cp850.decode(&[0x9B, 0xE0]), "øÓ");
        assert_eq!(Charset::Ansi.decode(&[0x80, 0x9F]), "€Ÿ");
    }

    #[test]
    fn latin_export_matches_the_first_displayed_byte_including_gaps() {
        for set in [Charset::Cp437, Charset::Cp850, Charset::Ansi] {
            for c in (0..=255u8).map(char::from).chain(['€', 'α', '█', '設', char::REPLACEMENT_CHARACTER]) {
                let first = (0..=255u8).find(|&b| set.char_of(b) == c);
                assert_eq!(set.byte_of(c), first, "{set:?} {c:?}");
            }
        }
    }

    #[test]
    fn spanish_letters_round_trip_in_every_set() {
        for set in [Charset::Cp850, Charset::Cp437, Charset::Ansi] {
            for c in "áéíóúñÑüÉ¿¡ºª".chars() {
                let b = set.byte_of(c).unwrap_or_else(|| panic!("{c} in {set:?}"));
                assert_eq!(set.char_of(b), c, "{set:?}");
            }
        }
        // 0xA4 is ñ in 850 and the currency sign in ANSI: the declared set decides.
        assert_eq!(Charset::Cp850.decode(&[0xA4]), "ñ");
        assert_eq!(Charset::Ansi.decode(&[0xA4]), "¤");
    }

    #[test]
    fn the_declared_set_is_read_from_the_header() {
        assert_eq!(declared(b"~V|x|FIEBDC-3/2020|p|h\\EUR|ANSI|c|1|\n~K|"), Charset::Ansi);
        assert_eq!(declared(b"~V||FIEBDC-3/98||||||\n"), Charset::Cp850);
        assert_eq!(declared(b"no header"), Charset::Cp850);
    }

    #[test]
    fn utf8_with_accents_is_read_as_utf8_whatever_it_declares() {
        let (t, utf8) = decode("~C|A||Peón|".as_bytes(), Charset::Cp850);
        assert!(utf8 && t.contains("Peón"));
        let (t, utf8) = decode(&[b'a', 0xA4], Charset::Cp850);
        assert!(!utf8 && t == "añ");
    }
}
