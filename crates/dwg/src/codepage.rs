// SPDX-License-Identifier: MIT OR Apache-2.0
//! Text of a file before 2007: bytes in the code page the file header names by number, with
//! characters outside it escaped as `\U+XXXX` or `\M+nXXXX`.

/// The `$DWGCODEPAGE` name of a code page number from the file header.
pub fn name(number: u16) -> Option<&'static str> {
    Some(match number {
        1 => "ASCII",
        2 => "ISO8859_1",
        3 => "ISO8859_2",
        4 => "ISO8859_3",
        5 => "ISO8859_4",
        6 => "ISO8859_5",
        7 => "ISO8859_6",
        8 => "ISO8859_7",
        9 => "ISO8859_8",
        10 => "ISO8859_9",
        11 => "DOS437",
        12 => "DOS850",
        13 => "DOS852",
        14 => "DOS855",
        15 => "DOS857",
        16 => "DOS860",
        17 => "DOS861",
        18 => "DOS863",
        19 => "DOS864",
        20 => "DOS865",
        21 => "DOS869",
        22 => "DOS932",
        23 => "MACINTOSH",
        24 => "BIG5",
        25 => "KSC5601",
        26 => "JOHAB",
        27 => "DOS866",
        28 => "ANSI_1250",
        29 => "ANSI_1251",
        30 => "ANSI_1252",
        31 => "GB2312",
        32 => "ANSI_1253",
        33 => "ANSI_1254",
        34 => "ANSI_1255",
        35 => "ANSI_1256",
        36 => "ANSI_1257",
        37 => "ANSI_874",
        38 => "ANSI_932",
        39 => "ANSI_936",
        40 => "ANSI_949",
        41 => "ANSI_950",
        42 => "ANSI_1361",
        43 => "ANSI_1200",
        44 => "ANSI_1258",
        _ => return None,
    })
}

/// Decode text in the code page `number`, resolving `\U+XXXX` and `\M+nXXXX` escapes. When the
/// code page is unknown, valid UTF-8 is taken as such and anything else as Windows-1252.
pub fn decode(bytes: &[u8], number: u16) -> String {
    if bytes.is_ascii() {
        return unescape(String::from_utf8_lossy(bytes).into_owned());
    }
    let text = name(number)
        .and_then(|n| nodalia_dxf::decode_code_page(bytes, n))
        .or_else(|| std::str::from_utf8(bytes).ok().map(str::to_string))
        .or_else(|| nodalia_dxf::decode_code_page(bytes, "ANSI_1252"))
        .unwrap_or_else(|| bytes.iter().copied().map(char::from).collect());
    unescape(text)
}

/// Decode UTF-16 text, whose escapes are resolved too.
pub(crate) fn decode_wide(units: &[u16]) -> String {
    unescape(String::from_utf16_lossy(units))
}

/// The value of the `\U+XXXX` escape at `i`.
fn unicode_escape(chars: &[char], i: usize) -> Option<u32> {
    let seq = chars.get(i..i.checked_add(7)?)?;
    let [b, u, plus, digits @ ..] = seq else { return None };
    if *b != '\\' || !u.eq_ignore_ascii_case(&'U') || *plus != '+' {
        return None;
    }
    digits.iter().try_fold(0u32, |v, c| Some(v * 16 + c.to_digit(16)?))
}

fn unescape(text: String) -> String {
    if !text.contains("\\U+") && !text.contains("\\u+") && !text.contains("\\M+") && !text.contains("\\m+") {
        return text;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if let Some(v) = unicode_escape(&chars, i) {
            // Characters beyond U+FFFF are a surrogate pair of escapes.
            if (0xD800..0xDC00).contains(&v)
                && let Some(low) = unicode_escape(&chars, i + 7).filter(|l| (0xDC00..0xE000).contains(l))
                && let Some(ch) = char::from_u32(0x10000 + ((v - 0xD800) << 10) + (low - 0xDC00))
            {
                out.push(ch);
                i += 14;
                continue;
            }
            if let Some(ch) = char::from_u32(v) {
                out.push(ch);
                i += 7;
                continue;
            }
        }
        // `\M+n` and four hex digits: eight characters.
        if c == '\\'
            && let Some(ch) = nodalia_dxf::mif_escape_at(&chars, i)
        {
            out.push(ch);
            i += 8;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_pages_and_escapes() {
        assert_eq!(decode(b"Caf\xE9", 30), "Café");
        assert_eq!(decode(b"\xCF\xF0\xE8\xE2\xE5\xF2", 29), "Привет");
        // Valid UTF-8 by accident: the code page still wins.
        assert_eq!(decode(b"\xD1\xB2", 29), "СІ");
        assert_eq!(decode(b"\x95\x5C", 38), "表");
        assert_eq!(decode("ñ".as_bytes(), 0), "ñ");
        assert_eq!(decode(b"\xF1", 999), "ñ");
        assert_eq!(decode(b"a\\U+00E9b\\U+20AC", 30), "aéb€");
        assert_eq!(decode(b"\\U+D83D\\U+DE00", 30), "😀");
        assert_eq!(decode(b"\\M+1955C!", 30), "表!");
        for bad in [&b"\\U+"[..], b"\\U+12", b"\\U+ZZZZ", b"\\U+D83D", b"\\M+", b"\\M+9", b"\\"] {
            assert_eq!(decode(bad, 30).as_bytes(), bad);
        }
    }

    #[test]
    fn every_number_and_byte_decodes_to_something() {
        let all: Vec<u8> = (0..=255).collect();
        for n in 0..60 {
            assert!(!decode(&all, n).is_empty());
        }
    }
}
