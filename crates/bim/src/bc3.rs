// SPDX-License-Identifier: MIT OR Apache-2.0
//! FIEBDC-3 (`.bc3`), the interchange format of Spanish construction price databases and
//! budgets: read a database or budget, compute its prices the way the standard says (a concept
//! with a decomposition is worth what its decomposition adds up to, rounded at every step with
//! the decimals of `~K`), and write a Forja budget as a `.bc3` other budgeting programs open.
//!
//! Written from the published description of the format (record types `~V ~K ~C ~D ~T ~M`, the
//! calculation rules). Records this reader does not use (`~E ~X ~G ~F ~L ~Q ~J ~P ~R ~A ~O ~W` and
//! the rest) are counted, never dropped silently: [`Bc3::ignored`] lists them.

pub mod charset;
mod write;

use std::collections::{BTreeMap, HashMap};

use crate::error::{Error, Result};
pub use write::{Written, write_budget};

/// Most concepts in one file.
pub const MAX_CONCEPTS: usize = 500_000;
/// Most decomposition lines in one file.
pub const MAX_LINES: usize = 5_000_000;
/// Deepest decomposition followed when pricing.
const MAX_DEPTH: usize = 64;

/// The decimals `~K` fixes: positive is exact, negative a maximum; both round to that many.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decimals {
    /// Factor and yield of a decomposition line, and their product.
    pub factor: u32,
    pub yield_: u32,
    /// Price of a simple element, of a composite element, and of a unit of work.
    pub simple: u32,
    pub composite: u32,
    pub work: u32,
    /// Amount of a decomposition line, and of budget lines, chapters and the total.
    pub line: u32,
    pub amount: u32,
    /// Total measurement of a line.
    pub measure: u32,
}

impl Default for Decimals {
    fn default() -> Self {
        Decimals { factor: 3, yield_: 3, simple: 2, composite: 2, work: 2, line: 2, amount: 2, measure: 2 }
    }
}

/// The percentages of `~K`: indirect costs, overheads, profit, tender reduction and VAT.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Coefficients {
    pub ci: f64,
    pub gg: f64,
    pub bi: f64,
    pub baja: f64,
    pub iva: f64,
}

/// A decomposition line: a child, its factor and its yield.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub code: String,
    pub factor: f64,
    pub yield_: f64,
    /// Percentage concepts this line declares (the fourth subfield of `~D`).
    pub declares: Vec<String>,
}

/// A concept: a chapter, a unit of work, a material, a labour or machinery rate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Concept {
    /// The first code, without the `#` marks.
    pub code: String,
    /// Other codes of the same concept.
    pub synonyms: Vec<String>,
    pub unit: String,
    pub summary: String,
    /// One price per price label of `~V`; fewer than labels means the last repeats.
    pub prices: Vec<f64>,
    /// The type: `0`-`5`, `EA`, `EU`, `EC`, `EF`, `OB`, `PA`, `PU`, or an index letter.
    pub kind: String,
    pub text: String,
    pub lines: Vec<Line>,
    pub root: bool,
    pub chapter: bool,
    /// The total measurement of the line in the budget (`~M`), when the file has one.
    pub measured: Option<f64>,
}

/// A BC3 file.
#[derive(Clone, Debug, Default)]
pub struct Bc3 {
    pub owner: String,
    pub version: String,
    pub program: String,
    pub header: String,
    /// The price labels (epochs, areas, currencies) of `~V`.
    pub labels: Vec<String>,
    pub charset: String,
    pub currency: String,
    /// 1 database, 2 budget, 3 certification, 4 update.
    pub info_type: Option<u8>,
    pub coefficients: Coefficients,
    pub decimals: Decimals,
    pub concepts: BTreeMap<String, Concept>,
    /// Concept codes in file order.
    pub order: Vec<String>,
    pub root: Option<String>,
    /// Records the reader does not use, by type letter.
    pub ignored: BTreeMap<char, usize>,
    pub warnings: Vec<String>,
}

/// One priced concept: what the price list holds.
#[derive(Clone, Debug, PartialEq)]
pub struct PriceEntry {
    pub code: String,
    pub unit: String,
    pub summary: String,
    /// The price the file declares in `~C` (`None` when it has none).
    pub declared: Option<f64>,
    /// The price its decomposition adds up to, or the declared one for a concept without one.
    pub price: f64,
    pub kind: String,
    pub composite: bool,
}

/// The economic summary of a budget.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    /// Execution material cost: the amount of the root concept.
    pub pem: f64,
    pub overhead: f64,
    pub profit: f64,
    pub reduction: f64,
    pub tax: f64,
    pub total: f64,
}

pub(crate) fn round_to(x: f64, d: u32) -> f64 {
    let m = 10f64.powi(d.min(9) as i32);
    let y = (x * m).abs().round() / m;
    if x < 0.0 { -y } else { y }
}

fn strip_marks(code: &str) -> (&str, usize) {
    let t = code.trim();
    let core = t.trim_end_matches('#');
    (core, t.len() - core.len())
}

fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() { None } else { t.parse::<f64>().ok().filter(|v| v.is_finite()) }
}

fn is_percent(code: &str) -> bool {
    code.contains('%') || code.contains('&')
}

/// The fields of a record (its letter excluded), with line breaks and the blanks around the
/// separators removed, as the standard says; `keep_breaks` keeps them (descriptive text).
fn fields(body: &str, keep_breaks: bool) -> Vec<String> {
    let body = body.strip_prefix('|').unwrap_or(body);
    body.split('|')
        .map(|f| {
            if keep_breaks {
                f.trim().to_string()
            } else {
                f.chars().filter(|c| *c != '\r' && *c != '\n').collect::<String>().split('\\').map(str::trim).collect::<Vec<_>>().join("\\")
            }
        })
        .collect()
}

fn subs(field: &str) -> Vec<&str> {
    field.split('\\').collect()
}

fn decimals_from(f1: &str, f3: &str) -> Decimals {
    let mut d = Decimals::default();
    let dec = |s: &str| number(s).map(|v| v.abs().min(9.0) as u32);
    let groups3 = subs(f3);
    if groups3.len() >= 14 {
        let get = |i: usize, slot: &mut u32| {
            if let Some(v) = groups3.get(i).and_then(|s| dec(s)) {
                *slot = v;
            }
        };
        get(1, &mut d.amount);
        get(3, &mut d.factor);
        get(4, &mut d.yield_);
        get(6, &mut d.work);
        get(7, &mut d.line);
        get(8, &mut d.simple);
        get(11, &mut d.measure);
        get(13, &mut d.composite);
    } else {
        // The older field: DN, DD, DS, DR, DI, DP, DC, DM, currency.
        let g = subs(f1);
        if let Some(v) = g.get(2).and_then(|s| dec(s)) {
            d.measure = v;
        }
        if let Some(v) = g.get(3).and_then(|s| dec(s)) {
            d.yield_ = v;
            d.factor = v;
        }
        if let Some(v) = g.get(4).and_then(|s| dec(s)) {
            d.line = v;
        }
        if let Some(v) = g.get(5).and_then(|s| dec(s)) {
            d.simple = v;
            d.composite = v;
            d.work = v;
        }
        if let Some(v) = g.get(6).and_then(|s| dec(s)) {
            d.amount = v;
        }
    }
    d
}

impl Bc3 {
    /// Read a `.bc3` file's bytes.
    pub fn read(bytes: &[u8]) -> Result<Bc3> {
        let (text, utf8) = charset::decode(bytes, charset::declared(bytes));
        let mut out = Bc3::default();
        if utf8 {
            out.warnings.push("the file is UTF-8 although FIEBDC-3 files are 850, 437 or ANSI: read as UTF-8".into());
        }
        let Some(first) = text.find('~') else {
            return Err(Error::Format("this is not a FIEBDC-3 file: no `~` record found".into()));
        };
        let mut total_lines = 0usize;
        let mut pending_m: Vec<Vec<String>> = Vec::new();
        for rec in text.get(first + 1..).unwrap_or_default().split('~') {
            let mut chars = rec.chars();
            let Some(kind) = chars.next().filter(char::is_ascii_alphabetic) else { continue };
            let body = chars.as_str();
            match kind {
                'V' => out.record_v(&fields(body, false)),
                'K' => out.record_k(&fields(body, false)),
                'C' => out.record_c(&fields(body, false))?,
                'D' | 'Y' => out.record_d(&fields(body, false), kind == 'Y', &mut total_lines)?,
                'T' => out.record_t(&fields(body, true)),
                'M' | 'N' => pending_m.push(fields(body, false)),
                other => *out.ignored.entry(other).or_insert(0) += 1,
            }
        }
        for m in pending_m {
            out.record_m(&m);
        }
        if out.concepts.is_empty() {
            return Err(Error::Format("this FIEBDC-3 file has no concepts (`~C` records)".into()));
        }
        Ok(out)
    }

    fn record_v(&mut self, f: &[String]) {
        let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        self.owner = at(0).into();
        self.version = at(1).split('\\').next().unwrap_or("").into();
        self.program = at(2).into();
        let mut head = at(3).split('\\');
        self.header = head.next().unwrap_or("").into();
        self.labels = head.filter(|s| !s.is_empty()).map(str::to_string).collect();
        self.charset = at(4).into();
        self.info_type = number(at(6)).map(|v| v as u8);
    }

    fn record_k(&mut self, f: &[String]) {
        let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        self.decimals = decimals_from(at(0), at(2));
        let p: Vec<f64> = subs(at(1)).iter().map(|s| number(s).unwrap_or(0.0)).collect();
        let g = |i: usize| p.get(i).copied().unwrap_or(0.0);
        self.coefficients = Coefficients { ci: g(0), gg: g(1), bi: g(2), baja: g(3), iva: g(4) };
        let (newer, older) = (subs(at(2)), subs(at(0)));
        self.currency = newer.get(14).or_else(|| older.get(8)).map_or(String::new(), |s| (*s).to_string());
    }

    fn record_c(&mut self, f: &[String]) -> Result<()> {
        let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        let codes: Vec<&str> = subs(at(0)).into_iter().filter(|c| !c.trim().is_empty()).collect();
        let Some(first) = codes.first() else { return Ok(()) };
        let (code, marks) = strip_marks(first);
        if code.is_empty() {
            return Ok(());
        }
        if self.concepts.len() >= MAX_CONCEPTS && !self.concepts.contains_key(code) {
            return Err(Error::TooLarge { what: "concept count", got: self.concepts.len() + 1, limit: MAX_CONCEPTS });
        }
        let known = self.concepts.contains_key(code);
        let c = self.concepts.entry(code.to_string()).or_default();
        c.code = code.to_string();
        // An empty field is "no information": a later `~C` only replaces what it carries.
        if !at(1).is_empty() {
            c.unit = at(1).into();
        }
        if !at(2).is_empty() {
            c.summary = at(2).into();
        }
        let prices: Vec<f64> = subs(at(3)).iter().filter(|s| !s.trim().is_empty()).filter_map(|s| number(s)).collect();
        if !prices.is_empty() {
            c.prices = prices;
        }
        if !at(5).is_empty() {
            c.kind = at(5).into();
        }
        c.synonyms = codes.iter().skip(1).map(|s| strip_marks(s).0.to_string()).collect();
        c.root |= marks >= 2;
        c.chapter |= marks == 1;
        if c.root {
            if let Some(old) = self.root.as_ref().filter(|r| *r != code) {
                self.warnings.push(format!("more than one root concept ({old} and {code}): the first is used"));
            } else {
                self.root = Some(code.to_string());
            }
        }
        if !known {
            self.order.push(code.to_string());
        }
        Ok(())
    }

    fn record_d(&mut self, f: &[String], append: bool, total: &mut usize) -> Result<()> {
        let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
        let (parent, _) = strip_marks(at(0));
        if parent.is_empty() {
            return Ok(());
        }
        // The third field has groups of four, the second groups of three: the third wins.
        let (src, size) = if at(2).trim().is_empty() { (at(1), 3) } else { (at(2), 4) };
        let items = subs(src);
        let mut lines = Vec::new();
        for g in items.chunks(size) {
            let Some(child) = g.first().map(|s| strip_marks(s).0).filter(|s| !s.is_empty()) else { continue };
            *total += 1;
            if *total > MAX_LINES {
                return Err(Error::TooLarge { what: "decomposition lines", got: *total, limit: MAX_LINES });
            }
            lines.push(Line {
                code: child.to_string(),
                factor: g.get(1).and_then(|s| number(s)).unwrap_or(1.0),
                yield_: g.get(2).and_then(|s| number(s)).unwrap_or(1.0),
                declares: g.get(3).map(|s| s.split(';').filter(|c| !c.is_empty()).map(str::to_string).collect()).unwrap_or_default(),
            });
        }
        let c = self.concepts.entry(parent.to_string()).or_insert_with(|| Concept { code: parent.to_string(), ..Concept::default() });
        if append {
            c.lines.extend(lines);
        } else {
            c.lines = lines;
        }
        Ok(())
    }

    fn record_t(&mut self, f: &[String]) {
        let (code, _) = strip_marks(f.first().map_or("", String::as_str));
        if let (Some(c), Some(t)) = (self.concepts.get_mut(code), f.get(1)) {
            c.text = t.clone();
        }
    }

    fn record_m(&mut self, f: &[String]) {
        let who = f.first().map_or("", String::as_str);
        let child = strip_marks(who.rsplit('\\').next().unwrap_or("")).0;
        if let (Some(c), Some(total)) = (self.concepts.get_mut(child), f.get(2).and_then(|s| number(s))) {
            c.measured = Some(total);
        }
    }

    /// The price of `code` at price label `level` (0 is the first), computed from its
    /// decomposition when it has one. `None` when the concept does not exist or its
    /// decomposition loops or goes too deep.
    pub fn price(&self, code: &str, level: usize) -> Option<f64> {
        let mut memo = HashMap::new();
        self.price_in(strip_marks(code).0, level, &mut memo, &mut Vec::new())
    }

    fn declared(&self, c: &Concept, level: usize) -> Option<f64> {
        c.prices.get(level).or_else(|| c.prices.last()).copied()
    }

    fn price_in(&self, code: &str, level: usize, memo: &mut HashMap<String, Option<f64>>, stack: &mut Vec<String>) -> Option<f64> {
        if let Some(v) = memo.get(code) {
            return *v;
        }
        let c = self.concepts.get(code)?;
        if stack.len() >= MAX_DEPTH || stack.iter().any(|s| s == code) {
            return None;
        }
        if c.lines.is_empty() {
            let v = self.declared(c, level).map(|p| round_to(p, self.decimals.simple));
            memo.insert(code.to_string(), v);
            return v;
        }
        stack.push(code.to_string());
        let direct = self.lines_amount(c, level, memo, stack);
        stack.pop();
        let direct = direct?;
        let price = if c.root || c.chapter {
            round_to(direct, self.decimals.amount)
        } else {
            let indirect = round_to(direct * self.coefficients.ci / 100.0, self.decimals.line);
            let with = if c.kind == "PU" { direct } else { direct + indirect };
            round_to(with, self.decimals.work)
        };
        memo.insert(code.to_string(), Some(price));
        Some(price)
    }

    /// The direct cost of `c`: the sum of the amounts of its lines. A chapter or the root adds
    /// the amounts of what hangs from it, `yield × price` rounded to the budget's decimals.
    fn lines_amount(&self, c: &Concept, level: usize, memo: &mut HashMap<String, Option<f64>>, stack: &mut Vec<String>) -> Option<f64> {
        let mut amounts: Vec<(&Line, f64)> = Vec::with_capacity(c.lines.len());
        for l in &c.lines {
            let amount = if is_percent(&l.code) {
                let prefix = l.code.split(['%', '&']).next().unwrap_or("");
                let explicit = amounts.iter().any(|(p, _)| p.declares.contains(&l.code));
                let base: f64 = amounts
                    .iter()
                    .filter(|(p, _)| !(p.code.contains('%')))
                    .filter(|(p, _)| if explicit { p.declares.contains(&l.code) } else { p.code.starts_with(prefix) })
                    .map(|(_, a)| *a)
                    .sum();
                round_to(base * l.yield_, self.decimals.line)
            } else {
                let child = self.concepts.get(&l.code);
                let p = self.price_in(&l.code, level, memo, stack)?;
                if c.root || c.chapter {
                    // A chapter inside a chapter is not scaled; a unit of work is measured.
                    let q = if child.is_some_and(|ch| ch.chapter) { 1.0 } else { round_to(l.factor * l.yield_, self.decimals.measure) };
                    round_to(q * p, self.decimals.amount)
                } else {
                    let q = round_to(round_to(l.factor, self.decimals.factor) * round_to(l.yield_, self.decimals.yield_), self.decimals.yield_);
                    round_to(q * p, self.decimals.line)
                }
            };
            amounts.push((l, amount));
        }
        Some(amounts.iter().map(|(_, a)| a).sum())
    }

    /// Every concept that is worth a unit price (not the root, not a chapter, not a percentage),
    /// priced at label `level`, in file order.
    pub fn price_list(&self, level: usize) -> Vec<PriceEntry> {
        let mut memo = HashMap::new();
        self.order
            .iter()
            .filter_map(|code| {
                let c = self.concepts.get(code)?;
                if c.root || c.chapter || is_percent(&c.code) {
                    return None;
                }
                let price = self.price_in(code, level, &mut memo, &mut Vec::new())?;
                Some(PriceEntry {
                    code: c.code.clone(),
                    unit: c.unit.clone(),
                    summary: c.summary.clone(),
                    declared: self.declared(c, level),
                    price,
                    kind: c.kind.clone(),
                    composite: !c.lines.is_empty(),
                })
            })
            .collect()
    }

    /// Prices whose declared value matches neither what the decomposition adds up to nor what it
    /// adds up to before the indirect costs of `~K` (files differ on whether `~C` carries them).
    /// The decomposition wins, as the standard says; this lists where the file disagrees with it.
    pub fn disagreements(&self, level: usize) -> Vec<PriceEntry> {
        let mut direct = self.clone();
        direct.coefficients.ci = 0.0;
        let before: HashMap<String, f64> = direct.price_list(level).into_iter().map(|e| (e.code, e.price)).collect();
        let tol = 0.5 * 10f64.powi(-(self.decimals.work as i32));
        self.price_list(level)
            .into_iter()
            .filter(|e| {
                e.composite && e.declared.is_some_and(|d| (d - e.price).abs() > tol && before.get(&e.code).is_none_or(|b| (d - b).abs() > tol))
            })
            .collect()
    }

    /// The economic summary of a budget: the amount of the root, then overheads, profit, the
    /// tender reduction and VAT with the percentages of `~K`.
    pub fn summary(&self, level: usize) -> Option<Summary> {
        let root = self.root.as_deref()?;
        let pem = self.price(root, level)?;
        let (k, d) = (self.coefficients, self.decimals.amount);
        let overhead = round_to(pem * k.gg / 100.0, d);
        let profit = round_to(pem * k.bi / 100.0, d);
        let before = pem + overhead + profit;
        let reduction = round_to(before * k.baja / 100.0, d);
        let taxable = before - reduction;
        let tax = round_to(taxable * k.iva / 100.0, d);
        Some(Summary { pem, overhead, profit, reduction, tax, total: round_to(taxable + tax, d) })
    }
}

#[cfg(test)]
mod tests;
