// SPDX-License-Identifier: MIT OR Apache-2.0
//! R2000 text fields. Do not treat an arbitrary header index as a Windows code page.
use std::borrow::Cow;

pub(crate) fn decode(bytes: Vec<u8>, index: u16) -> String {
    // Preserve UTF-8 emitted by modern writers. Index 30 names ANSI_1252.
    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) if index == 30 => nodalia_codepage::decode(1252, e.as_bytes()),
        Err(e) => e.into_bytes().into_iter().map(char::from).collect(),
    };
    match escapes(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(s) => s,
    }
}

fn unit(s: &str) -> Option<u16> {
    let digits = s.strip_prefix("\\U+")?.get(..4)?;
    if !digits.bytes().all(|n| n.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

// Literal backslash pairs, broken escapes and unmatched surrogates stay intact.
fn escapes(mut s: &str) -> Cow<'_, str> {
    if !s.contains("\\U+") {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    while let Some(i) = s.find('\\') {
        out.push_str(&s[..i]);
        s = &s[i..];
        if s.starts_with("\\\\") {
            out.push_str("\\\\");
            s = &s[2..];
            continue;
        }
        if let Some(first) = unit(s) {
            if let Some(c) = char::from_u32(u32::from(first)) {
                out.push(c);
                s = &s[7..];
                continue;
            }
            if let Some(Ok(c)) = unit(&s[7..]).and_then(|last| char::decode_utf16([first, last]).next()) {
                out.push(c);
                s = &s[14..];
                continue;
            }
        }
        out.push('\\');
        s = &s[1..];
    }
    out.push_str(s);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_30_preserves_windows_punctuation() {
        assert_eq!(decode(b"\x93Plano\x94 \x96 10\x80".to_vec(), 30), "“Plano” – 10€");
        assert_eq!(decode("Cañón 日本".as_bytes().to_vec(), 30), "Cañón 日本");
        assert_eq!(decode(vec![0xe9, 0x80], 0xffff), "é\u{80}");
    }
    #[test]
    fn escapes_keep_surrogate_pairs_and_cjk() {
        assert_eq!(escapes(r"abc\U+65e5\U+672C\U+D83D\U+DE80"), "abc日本🚀");
        assert_eq!(escapes(r"\U+005cU+0041"), r"\U+0041");
    }
    #[test]
    fn damaged_text_stays_readable() {
        for raw in [r"\U+", r"\U+12X4", r"\\U+0041", r"\U+DABC", r"\U+DE00", r"ñ\U+123漢", r"\U+123", r"\U++111"] {
            assert_eq!(escapes(raw), raw);
        }
        assert_eq!(escapes(r"\U+D800\U+0041"), r"\U+D800A");
    }
}
