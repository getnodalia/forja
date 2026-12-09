// SPDX-License-Identifier: MIT OR Apache-2.0
//! A budget from a takeoff: every price rule measures the elements it matches (a count, a length,
//! an area or a volume) and multiplies by its unit price. Elements no rule matches are listed,
//! never priced at zero in silence.

use crate::element::{Element, Kind};
use crate::error::{Error, Result, finite};
use crate::quantity::{csv_cell, quantities};

/// What a price rule measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Count,
    Length,
    Area,
    Volume,
}

impl Measure {
    pub fn parse(s: &str) -> Option<Measure> {
        match s.trim().to_ascii_lowercase().as_str() {
            "count" | "ud" | "u" | "unit" | "units" => Some(Measure::Count),
            "length" | "m" | "ml" => Some(Measure::Length),
            "area" | "m2" | "m²" => Some(Measure::Area),
            "volume" | "m3" | "m³" => Some(Measure::Volume),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Measure::Count => "count",
            Measure::Length => "length",
            Measure::Area => "area",
            Measure::Volume => "volume",
        }
    }

    /// The unit label of a quantity in metres.
    pub fn unit(self) -> &'static str {
        match self {
            Measure::Count => "ud",
            Measure::Length => "m",
            Measure::Area => "m²",
            Measure::Volume => "m³",
        }
    }
}

/// A unit price for the elements that match it.
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub code: String,
    pub description: String,
    /// Only this kind of element; `None` matches every kind.
    pub kind: Option<Kind>,
    /// Only this material (case does not matter); `None` matches every material.
    pub material: Option<String>,
    /// Only this level; `None` matches every level.
    pub level: Option<String>,
    pub measure: Measure,
    /// Price per unit of the measure, in the budget's currency.
    pub unit_price: f64,
}

impl Price {
    fn matches(&self, e: &Element) -> bool {
        self.kind.is_none_or(|k| k == e.kind)
            && self.material.as_deref().is_none_or(|m| m.eq_ignore_ascii_case(&e.material))
            && self.level.as_deref().is_none_or(|l| l.eq_ignore_ascii_case(&e.level))
    }
}

/// Percentages added to the cost of execution.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surcharges {
    /// General expenses.
    pub overhead: f64,
    /// Contractor's profit.
    pub profit: f64,
    /// Value-added tax, on the sum of the above.
    pub tax: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub code: String,
    pub description: String,
    pub measure: Measure,
    /// In metres, square metres, cubic metres or units.
    pub quantity: f64,
    pub unit_price: f64,
    pub amount: f64,
    /// Elements that matched.
    pub elements: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    pub lines: Vec<Line>,
    /// The cost of execution: the sum of the lines.
    pub subtotal: f64,
    pub overhead: f64,
    pub profit: f64,
    pub before_tax: f64,
    pub tax: f64,
    pub total: f64,
    /// 1-based positions of the elements no price rule matched.
    pub unpriced: Vec<usize>,
}

/// Most price rules in one budget.
pub const MAX_PRICES: usize = 10_000;

/// Prices `elements` with `prices`; lengths, areas and volumes are converted to metres with `metres`
/// (metres per drawing unit).
pub fn budget(elements: &[Element], prices: &[Price], metres: f64, surcharges: Surcharges) -> Result<Budget> {
    if prices.len() > MAX_PRICES {
        return Err(Error::TooLarge { what: "price list", got: prices.len(), limit: MAX_PRICES });
    }
    if !(metres.is_finite() && metres > 0.0 && metres <= 1.0e6) {
        return Err(Error::Invalid("metres per drawing unit must be a number above 0".into()));
    }
    for (what, v) in [("overhead", surcharges.overhead), ("profit", surcharges.profit), ("tax", surcharges.tax)] {
        finite(what, v)?;
        if !(0.0..=1000.0).contains(&v) {
            return Err(Error::Invalid(format!("{what} must be a percentage from 0 to 1000")));
        }
    }
    for p in prices {
        finite("a unit price", p.unit_price)?;
        if p.unit_price < 0.0 || p.unit_price > 1.0e12 {
            return Err(Error::Invalid(format!("the unit price of {} must be from 0 to 1e12", p.code)));
        }
    }
    let mut lines: Vec<Line> = prices
        .iter()
        .map(|p| Line {
            code: p.code.clone(),
            description: p.description.clone(),
            measure: p.measure,
            quantity: 0.0,
            unit_price: p.unit_price,
            amount: 0.0,
            elements: 0,
        })
        .collect();
    let mut unpriced = Vec::new();
    for (i, e) in elements.iter().enumerate() {
        let q = quantities(e).map_err(|err| Error::Invalid(format!("element {}: {err}", i + 1)))?;
        let mut priced = false;
        for (p, line) in prices.iter().zip(lines.iter_mut()) {
            if !p.matches(e) {
                continue;
            }
            priced = true;
            line.elements += 1;
            line.quantity += match p.measure {
                Measure::Count => 1.0,
                Measure::Length => q.length * metres,
                Measure::Area => q.area(e.kind) * metres * metres,
                Measure::Volume => q.net_volume * metres * metres * metres,
            };
        }
        if !priced {
            unpriced.push(i + 1);
        }
    }
    for l in &mut lines {
        l.amount = l.quantity * l.unit_price;
    }
    let subtotal: f64 = lines.iter().map(|l| l.amount).sum();
    let overhead = subtotal * surcharges.overhead / 100.0;
    let profit = subtotal * surcharges.profit / 100.0;
    let before_tax = subtotal + overhead + profit;
    let tax = before_tax * surcharges.tax / 100.0;
    let total = before_tax + tax;
    if !total.is_finite() {
        return Err(Error::Invalid("the budget overflows; check the unit prices and the units".into()));
    }
    Ok(Budget { lines, subtotal, overhead, profit, before_tax, tax, total, unpriced })
}

/// The budget as CSV text: one row per price, then the totals.
pub fn budget_csv(b: &Budget, decimals: usize) -> String {
    let mut out = String::from("code,description,unit,quantity,unit_price,amount\n");
    for l in &b.lines {
        out.push_str(&format!(
            "{},{},{},{:.d$},{:.d$},{:.d$}\n",
            csv_cell(&l.code),
            csv_cell(&l.description),
            l.measure.unit(),
            l.quantity,
            l.unit_price,
            l.amount,
            d = decimals
        ));
    }
    for (label, v) in [
        ("Execution cost", b.subtotal),
        ("Overhead", b.overhead),
        ("Profit", b.profit),
        ("Before tax", b.before_tax),
        ("Tax", b.tax),
        ("Total", b.total),
    ] {
        out.push_str(&format!(",{label},,,,{v:.d$}\n", d = decimals));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Form;
    use forja_geom::Vec2;

    fn wall(material: &str) -> Element {
        let mut e = Element::new(Kind::Wall, Form::Wall { path: vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)], thickness: 0.2 }, 0.0, 3.0);
        e.material = material.into();
        e
    }

    fn price(code: &str, kind: Option<Kind>, material: Option<&str>, measure: Measure, unit_price: f64) -> Price {
        Price { code: code.into(), description: code.into(), kind, material: material.map(str::to_string), level: None, measure, unit_price }
    }

    #[test]
    fn rules_measure_and_add_up() {
        let els = [wall("Brick"), wall("Concrete")];
        let prices = [
            price("brick", Some(Kind::Wall), Some("brick"), Measure::Area, 50.0),
            price("plaster", Some(Kind::Wall), None, Measure::Area, 10.0),
            price("conc", Some(Kind::Wall), Some("Concrete"), Measure::Volume, 200.0),
        ];
        let b = budget(&els, &prices, 1.0, Surcharges { overhead: 13.0, profit: 6.0, tax: 21.0 }).unwrap();
        assert!((b.lines[0].amount - 30.0 * 50.0).abs() < 1e-9);
        assert!((b.lines[1].quantity - 60.0).abs() < 1e-9);
        assert!((b.lines[2].amount - 6.0 * 200.0).abs() < 1e-9);
        let sub = 1500.0 + 600.0 + 1200.0;
        assert!((b.subtotal - sub).abs() < 1e-9);
        assert!((b.total - sub * 1.19 * 1.21).abs() < 1e-6);
        assert!(b.unpriced.is_empty());
    }

    #[test]
    fn unmatched_elements_are_listed() {
        let col = Element::new(Kind::Column, Form::Rect { center: Vec2::new(0.0, 0.0), width: 0.4, depth: 0.4, rotation: 0.0 }, 0.0, 3.0);
        let b = budget(&[wall("Brick"), col], &[price("w", Some(Kind::Wall), None, Measure::Count, 100.0)], 1.0, Surcharges::default()).unwrap();
        assert_eq!(b.unpriced, vec![2]);
        assert!((b.total - 100.0).abs() < 1e-9);
    }

    #[test]
    fn drawing_units_convert_to_metres() {
        // A 10 m wall drawn in centimetres.
        let mut e = wall("");
        e.form = Form::Wall { path: vec![Vec2::new(0.0, 0.0), Vec2::new(1000.0, 0.0)], thickness: 20.0 };
        e.height = 300.0;
        let b = budget(&[e], &[price("a", None, None, Measure::Area, 1.0)], 0.01, Surcharges::default()).unwrap();
        assert!((b.lines[0].quantity - 30.0).abs() < 1e-9);
    }

    #[test]
    fn hostile_inputs_are_errors() {
        let els = [wall("")];
        let p = [price("a", None, None, Measure::Count, 1.0)];
        assert!(budget(&els, &p, 0.0, Surcharges::default()).is_err());
        assert!(budget(&els, &p, f64::NAN, Surcharges::default()).is_err());
        assert!(budget(&els, &p, 1.0, Surcharges { tax: -1.0, ..Surcharges::default() }).is_err());
        assert!(budget(&els, &[price("a", None, None, Measure::Count, f64::INFINITY)], 1.0, Surcharges::default()).is_err());
        assert!(budget(&els, &[price("a", None, None, Measure::Count, 1.0e12)], 1.0, Surcharges { tax: 1000.0, ..Surcharges::default() }).is_ok());
    }

    #[test]
    fn csv_ends_with_the_totals() {
        let b = budget(&[wall("")], &[price("a,b", None, None, Measure::Count, 2.0)], 1.0, Surcharges::default()).unwrap();
        let csv = budget_csv(&b, 2);
        assert!(csv.starts_with("code,description,unit,quantity,unit_price,amount\n\"a,b\",\"a,b\",ud,1.00,2.00,2.00\n"));
        assert!(csv.trim_end().ends_with(",Total,,,,2.00"));
    }
}
