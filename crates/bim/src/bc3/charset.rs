// SPDX-License-Identifier: MIT OR Apache-2.0
//! The character sets a FIEBDC-3 file declares (`~V`, field 5): 850 when empty, 437, and ANSI
//! (Windows-1252). A file whose bytes are valid UTF-8 with accented letters is read as UTF-8
//! whatever it declares, because that is what the exporters that ignore the standard write.

const CP850: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£',
    'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©', '╣',
    '║', '╗', '╝', '¢', '¥', '┐', '└', '┴', '┬', '├', '─', '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦', '╠', '═', '╬', '¤', 'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í',
    'Î', 'Ï', '┘', '┌', '█', '▄', '¦', 'Ì', '▀', 'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´', '\u{ad}', '±', '‗',
    '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{a0}',
];

const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£',
    '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣',
    '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓',
    '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±', '≥', '≤',
    '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// Windows-1252 from 0x80 to 0x9F (the rest of the set is Latin-1); `None` where it has no letter.
const WIN1252_HIGH: [Option<char>; 32] = [
    Some('€'),
    None,
    Some('‚'),
    Some('ƒ'),
    Some('„'),
    Some('…'),
    Some('†'),
    Some('‡'),
    Some('ˆ'),
    Some('‰'),
    Some('Š'),
    Some('‹'),
    Some('Œ'),
    None,
    Some('Ž'),
    None,
    None,
    Some('‘'),
    Some('’'),
    Some('“'),
    Some('”'),
    Some('•'),
    Some('–'),
    Some('—'),
    Some('˜'),
    Some('™'),
    Some('š'),
    Some('›'),
    Some('œ'),
    None,
    Some('ž'),
    Some('Ÿ'),
];

/// A declared character set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Cp850,
    Cp437,
    Ansi,
}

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

    fn char_of(self, b: u8) -> char {
        if b < 0x80 {
            return char::from(b);
        }
        let i = usize::from(b - 0x80);
        match self {
            Charset::Cp850 => CP850.get(i).copied().unwrap_or('\u{fffd}'),
            Charset::Cp437 => CP437.get(i).copied().unwrap_or('\u{fffd}'),
            Charset::Ansi => {
                if b < 0xA0 {
                    WIN1252_HIGH.get(i).copied().flatten().unwrap_or('\u{fffd}')
                } else {
                    char::from(b)
                }
            }
        }
    }

    pub fn decode(self, bytes: &[u8]) -> String {
        bytes.iter().map(|b| self.char_of(*b)).collect()
    }

    /// The byte of `c`, or `None` when the set has no such letter.
    pub fn byte_of(self, c: char) -> Option<u8> {
        if c.is_ascii() {
            return u8::try_from(u32::from(c)).ok();
        }
        (0x80u8..=0xFF).find(|b| self.char_of(*b) == c)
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
