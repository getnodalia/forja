// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Forja budget as a FIEBDC-3 budget file (`~V` type 2): a root, one chapter, and one unit of
//! work per priced line with its measurement, so a budgeting program opens it and reaches the
//! same total. Numbers carry up to six decimals (the `~K` says so) so nothing is rounded away.

use std::collections::HashSet;

use super::charset::Charset;
use crate::budget::{Budget, Measure, Surcharges};
use crate::error::{Error, Result};

/// A written file and what had to be changed to fit the format.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// Letters ANSI has no byte for, written as `?`.
    pub replaced_chars: usize,
    /// Codes that had to change to be valid, unique FIEBDC-3 codes: (asked, written).
    pub renamed: Vec<(String, String)>,
    /// Units of work written (lines with a quantity).
    pub items: usize,
}

fn unit_of(m: Measure) -> &'static str {
    match m {
        Measure::Count => "u",
        Measure::Length => "m",
        Measure::Area => "m2",
        Measure::Volume => "m3",
    }
}

fn code_ok(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, 'ñ' | 'Ñ' | '-' | '.' | '$' | '_')
}

/// A valid code of at most 20 characters that is not in `used` yet.
fn clean_code(asked: &str, fallback: &str, used: &mut HashSet<String>) -> String {
    let mut base: String = asked.trim().chars().map(|c| if code_ok(c) { c } else { '_' }).take(20).collect();
    if base.is_empty() || base.chars().all(|c| c == '_') {
        base = fallback.to_string();
    }
    let mut code = base.clone();
    let mut n = 1usize;
    while used.contains(&code.to_ascii_uppercase()) {
        n += 1;
        let tag = format!("-{n}");
        code = format!("{}{tag}", base.chars().take(20usize.saturating_sub(tag.len())).collect::<String>());
    }
    used.insert(code.to_ascii_uppercase());
    code
}

fn text(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || matches!(c, '|' | '\\' | '~') { ' ' } else { c }).take(255).collect::<String>().trim().to_string()
}

fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" || s == "-0" { "0".into() } else { s.into() }
}

/// Write `b` (only the lines that have a quantity) as a FIEBDC-3 budget titled `title`.
pub fn write_budget(b: &Budget, title: &str, s: Surcharges) -> Result<Written> {
    let lines: Vec<_> = b.lines.iter().filter(|l| l.quantity > 0.0 && l.quantity.is_finite()).collect();
    if lines.is_empty() {
        return Err(Error::Invalid("the budget has no priced line with a quantity: there is nothing to write".into()));
    }
    let title = if text(title).is_empty() { "Forja".to_string() } else { text(title) };
    let mut used = HashSet::new();
    let root = clean_code("OBRA", "OBRA", &mut used);
    let chapter = clean_code("CAP01", "CAP01", &mut used);
    let mut renamed = Vec::new();
    let mut items = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let code = clean_code(&l.code, &format!("P{}", i + 1), &mut used);
        if code != l.code {
            renamed.push((l.code.clone(), code.clone()));
        }
        items.push((code, *l));
    }
    let pem: f64 = items.iter().map(|(_, l)| l.amount).sum();
    let mut out = String::new();
    let mut rec = |s: String| {
        out.push_str(&s);
        out.push_str("\r\n");
    };
    rec(format!("~V||FIEBDC-3/2020|Forja {}|{}\\EUR|ANSI||2||||", env!("CARGO_PKG_VERSION"), title));
    rec(format!(
        "~K|-6\\-6\\-6\\-6\\-6\\-6\\-6\\-6\\EUR\\|0\\{}\\{}\\0\\{}|-6\\-6\\\\-6\\-6\\\\-6\\-6\\-6\\-6\\-6\\-6\\-6\\-6\\EUR\\||",
        num(s.overhead),
        num(s.profit),
        num(s.tax)
    ));
    rec(format!("~C|{root}##||{title}|{}\\||0|", num(pem)));
    rec(format!("~D|{root}##|{chapter}#\\1\\1\\|"));
    rec(format!("~C|{chapter}#||{title}|{}\\||0|", num(pem)));
    let children: String = items.iter().map(|(c, l)| format!("{c}\\1\\{}\\", num(l.quantity))).collect();
    rec(format!("~D|{chapter}#|{children}|"));
    for (c, l) in &items {
        rec(format!("~C|{c}|{}|{}|{}\\||EU|", unit_of(l.measure), text(&l.description), num(l.unit_price)));
    }
    for (n, (c, l)) in items.iter().enumerate() {
        rec(format!("~M|{chapter}#\\{c}|1\\{}\\|{}|\\Forja takeoff\\{}\\\\\\|", n + 1, num(l.quantity), num(l.quantity)));
    }
    let mut replaced = 0usize;
    let bytes: Vec<u8> = out
        .chars()
        .map(|c| {
            Charset::Ansi.byte_of(c).unwrap_or_else(|| {
                replaced += 1;
                b'?'
            })
        })
        .collect();
    Ok(Written { bytes, replaced_chars: replaced, renamed, items: items.len() })
}
