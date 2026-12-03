// SPDX-License-Identifier: MIT OR Apache-2.0
//! Survey point files: the plain-text lists a total station, a GNSS receiver or a spreadsheet
//! produces, one point per line (point number, northing, easting, elevation, description and
//! the other orders of those five fields).
//!
//! The reader works out the delimiter and the column order when it is not told, skips a header
//! line and comments, keeps going past a bad line (reporting it) and refuses nothing but a file
//! with no usable point. Every number is checked for being finite and of a sane size. The writer
//! is the exact inverse, so a list read and written back keeps its points.

use forja_geom::Vec3;

use crate::error::{Error, Result};

/// Most points one file may hold.
pub const MAX_POINTS: usize = 5_000_000;
/// Largest coordinate magnitude accepted (a metre-sized planet is 1e7; this leaves room for
/// millimetre or foot units without admitting an overflowing value).
const MAX_COORD: f64 = 1.0e12;
/// Most bad lines described in the warnings; the rest are only counted.
const MAX_BAD_LINES: usize = 20;

/// What one column of a survey line holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    /// The point number or name.
    Number,
    /// Northing: the Y coordinate.
    Northing,
    /// Easting: the X coordinate.
    Easting,
    /// The elevation: the Z coordinate.
    Elevation,
    /// The description or feature code (the rest of the line when the delimiter is a space).
    Description,
}

/// The order of the columns, such as `PNEZD`.
///
/// Letters: `P` point number, `N` northing, `E` easting, `Z` elevation, `D` description; `X` is
/// the same as `E` and `Y` the same as `N`, so `XYZ` and `PXYZD` work too. Order matters: `PNEZD`
/// puts northing first (the convention of survey data), `PXYZD` puts easting first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Layout(pub Vec<Field>);

impl Layout {
    /// Read a layout such as `PNEZD`, `penzd`, `x,y,z` or `P-E-N-Z-D`.
    pub fn parse(text: &str) -> Result<Layout> {
        let mut fields = Vec::new();
        for c in text.chars().filter(|c| c.is_alphabetic()) {
            let f = match c.to_ascii_uppercase() {
                'P' => Field::Number,
                'N' | 'Y' => Field::Northing,
                'E' | 'X' => Field::Easting,
                'Z' => Field::Elevation,
                'D' => Field::Description,
                other => return Err(Error::Invalid(format!("`{other}` is not a column letter (use P, N, E, Z, D, X or Y)"))),
            };
            if fields.contains(&f) {
                return Err(Error::Invalid(format!("the column order `{text}` names a column twice")));
            }
            fields.push(f);
        }
        let has = |f| fields.contains(&f);
        if !has(Field::Northing) || !has(Field::Easting) {
            return Err(Error::Invalid(format!("the column order `{text}` needs both an easting (E or X) and a northing (N or Y)")));
        }
        Ok(Layout(fields))
    }

    /// The letters, `PNEZD` style (`X` and `Y` are written as `E` and `N`).
    pub fn name(&self) -> String {
        self.0
            .iter()
            .map(|f| match f {
                Field::Number => 'P',
                Field::Northing => 'N',
                Field::Easting => 'E',
                Field::Elevation => 'Z',
                Field::Description => 'D',
            })
            .collect()
    }

    fn index(&self, f: Field) -> Option<usize> {
        self.0.iter().position(|x| *x == f)
    }
}

/// One survey point.
#[derive(Clone, Debug, PartialEq)]
pub struct SurveyPoint {
    /// The point number or name (empty when the file has none).
    pub number: String,
    /// Easting, northing and elevation as X, Y and Z (elevation 0 when the file has none).
    pub p: Vec3,
    /// The description or feature code (empty when the file has none).
    pub description: String,
}

/// A survey file read.
#[derive(Clone, Debug)]
pub struct Survey {
    pub points: Vec<SurveyPoint>,
    /// The column order used.
    pub layout: Layout,
    /// The delimiter used (`' '` means any run of spaces and tabs).
    pub delimiter: char,
    /// Lines skipped and why (at most a few, then a count).
    pub warnings: Vec<String>,
}

/// Which delimiter separates the fields of `text`: tab, semicolon, comma, otherwise whitespace.
pub fn detect_delimiter(text: &str) -> char {
    let lines = data_lines(text).take(20).collect::<Vec<_>>();
    for (d, least) in [('\t', 1), (';', 1), (',', 2)] {
        if !lines.is_empty() && lines.iter().all(|(_, l)| l.matches(d).count() >= least) {
            return d;
        }
    }
    ' '
}

/// The lines worth reading with their 1-based numbers: not empty, not a comment.
fn data_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
}

fn split(line: &str, delimiter: char, max_fields: Option<usize>) -> Vec<String> {
    if delimiter == ' ' {
        // Whitespace: the last field (a description) takes the rest of the line.
        let mut out = Vec::new();
        let mut rest = line.trim_start();
        while !rest.is_empty() {
            if max_fields.is_some_and(|m| out.len() + 1 == m) {
                out.push(rest.trim_end().to_string());
                break;
            }
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(rest[..end].trim_matches('"').to_string());
            rest = rest[end..].trim_start();
        }
        return out;
    }
    // Delimited: fields may be wrapped in double quotes, `""` is a quote inside one.
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == delimiter && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn number(text: &str, decimal_comma: bool) -> Option<f64> {
    let t = text.trim();
    let v: f64 = if decimal_comma { t.replace(',', ".").parse().ok()? } else { t.parse().ok()? };
    (v.is_finite() && v.abs() <= MAX_COORD).then_some(v)
}

/// Guess the column order from the first data line: 3 numbers are XYZ (easting, northing,
/// elevation), 4 are PNEZ (or XYZD when the last is text), 5 or more are
/// PNEZD. Survey data puts northing first; say the order when yours differs.
fn guess_layout(fields: &[String], decimal_comma: bool) -> Layout {
    let numeric = |i: usize| fields.get(i).is_some_and(|f| number(f, decimal_comma).is_some());
    let text = match fields.len() {
        0..=2 => "XY",
        3 => "XYZ",
        4 if numeric(0) && numeric(1) && numeric(2) && !numeric(3) => "XYZD",
        4 => "PNEZ",
        _ => "PNEZD",
    };
    Layout::parse(text).unwrap_or_else(|_| Layout(vec![Field::Easting, Field::Northing]))
}

/// Read a survey point file. `layout` and `delimiter` are guessed when `None`.
pub fn read(text: &str, layout: Option<&Layout>, delimiter: Option<char>) -> Result<Survey> {
    let text = text.trim_start_matches('\u{feff}');
    let delimiter = delimiter.unwrap_or_else(|| detect_delimiter(text));
    let decimal_comma = delimiter == ';' || (delimiter == '\t' && text.lines().take(5).any(|l| l.contains(',') && !l.contains('.')));
    let all: Vec<(usize, &str)> = data_lines(text).collect();
    let first_fields = all.first().map(|(_, l)| split(l, delimiter, None)).unwrap_or_default();
    let layout = match layout {
        Some(l) => l.clone(),
        None => {
            // A header line (names, not numbers, where the coordinates are) is not a guide.
            let probe = if is_header(&first_fields, decimal_comma) {
                all.get(1).map(|(_, l)| split(l, delimiter, None)).unwrap_or_default()
            } else {
                first_fields.clone()
            };
            guess_layout(&probe, decimal_comma)
        }
    };
    let max_fields = (delimiter == ' ' && layout.0.last() == Some(&Field::Description)).then_some(layout.0.len());
    let (ie, in_, iz) = (layout.index(Field::Easting), layout.index(Field::Northing), layout.index(Field::Elevation));
    let (ip, id) = (layout.index(Field::Number), layout.index(Field::Description));
    let need = ie.max(in_).max(iz).max(Some(0)).map_or(1, |m| m + 1);

    let mut points = Vec::new();
    let (mut bad, mut warnings) = (0usize, Vec::new());
    let mut seen_data = false;
    for (n, line) in all {
        let f = split(line, delimiter, max_fields);
        let coords = |i: Option<usize>| i.and_then(|i| f.get(i)).and_then(|t| number(t, decimal_comma));
        let (x, y) = (coords(ie), coords(in_));
        let z = if iz.is_some() { coords(iz) } else { Some(0.0) };
        let (Some(x), Some(y), Some(z)) = (x, y, z) else {
            if !seen_data && points.is_empty() && is_header(&f, decimal_comma) {
                continue; // a header line before the first point
            }
            bad += 1;
            if warnings.len() < MAX_BAD_LINES {
                let why =
                    if f.len() < need { format!("only {} of the {} columns", f.len(), need) } else { "a coordinate is not a number".to_string() };
                warnings.push(format!("line {n} skipped: {why}"));
            }
            continue;
        };
        seen_data = true;
        if points.len() >= MAX_POINTS {
            return Err(Error::TooLarge { what: "the survey file", got: points.len() + 1, limit: MAX_POINTS });
        }
        points.push(SurveyPoint {
            number: ip.and_then(|i| f.get(i)).cloned().unwrap_or_default(),
            p: Vec3::new(x, y, z),
            description: id.and_then(|i| f.get(i)).cloned().unwrap_or_default(),
        });
    }
    if bad > MAX_BAD_LINES {
        warnings.push(format!("{} more lines skipped", bad - MAX_BAD_LINES));
    }
    if points.is_empty() {
        return Err(Error::Format(match warnings.first() {
            Some(w) => format!("no survey points found ({w}); check the column order and the delimiter"),
            None => "no survey points found: the file is empty".to_string(),
        }));
    }
    Ok(Survey { points, layout, delimiter, warnings })
}

/// A line with no number among its leading fields is taken as a header (`Point,Northing,…`).
fn is_header(fields: &[String], decimal_comma: bool) -> bool {
    !fields.is_empty() && !fields.iter().take(4).any(|f| number(f, decimal_comma).is_some())
}

/// Write points in `layout`, separated by `delimiter` (`' '` pads nothing: one space).
///
/// Fields with the delimiter or a quote in them are quoted. Coordinates are written with up to
/// `decimals` places and no trailing zeros.
pub fn write(points: &[SurveyPoint], layout: &Layout, delimiter: char, decimals: usize) -> String {
    let decimals = decimals.min(12);
    let num = |v: f64| {
        let s = format!("{v:.decimals$}");
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    };
    let quote = |t: &str| {
        if delimiter != ' ' && (t.contains(delimiter) || t.contains('"')) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() }
    };
    let sep = delimiter.to_string();
    let mut out = String::new();
    for p in points {
        let cols: Vec<String> = layout
            .0
            .iter()
            .map(|f| match f {
                Field::Number => quote(&p.number),
                Field::Northing => num(p.p.y),
                Field::Easting => num(p.p.x),
                Field::Elevation => num(p.p.z),
                Field::Description => quote(&p.description),
            })
            .collect();
        out.push_str(&cols.join(&sep));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(n: &str, x: f64, y: f64, z: f64, d: &str) -> SurveyPoint {
        SurveyPoint { number: n.into(), p: Vec3::new(x, y, z), description: d.into() }
    }

    #[test]
    fn a_pnezd_csv_with_a_header_is_read_and_northing_comes_first() {
        let s = read("Point,Northing,Easting,Elevation,Description\n1,5000.5,2000.25,101.2,TREE\n2,5010,2005,100.9,\"EDGE, PAVED\"\n", None, None)
            .unwrap();
        assert_eq!(s.layout.name(), "PNEZD");
        assert_eq!(s.delimiter, ',');
        assert_eq!(s.points, vec![pt("1", 2000.25, 5000.5, 101.2, "TREE"), pt("2", 2005.0, 5010.0, 100.9, "EDGE, PAVED")]);
        assert!(s.warnings.is_empty());
    }

    #[test]
    fn whitespace_files_keep_the_description_with_spaces() {
        let s = read("# survey\n10 100.0 200.0 5.5 BUILDING CORNER\n11 101.0 201.0 5.6 FENCE\n", None, None).unwrap();
        assert_eq!(s.delimiter, ' ');
        assert_eq!(s.points[0].description, "BUILDING CORNER");
        assert_eq!(s.points[0].p, Vec3::new(200.0, 100.0, 5.5));
    }

    #[test]
    fn three_numbers_are_x_y_z_and_an_explicit_order_overrides_the_guess() {
        let s = read("1 2 3\n4 5 6\n", None, None).unwrap();
        assert_eq!(s.points[0].p, Vec3::new(1.0, 2.0, 3.0));
        let l = Layout::parse("PENZ").unwrap();
        let s = read("7,300,400,9\n", Some(&l), Some(',')).unwrap();
        assert_eq!(s.points[0], pt("7", 300.0, 400.0, 9.0, ""));
    }

    #[test]
    fn semicolon_files_may_use_decimal_commas() {
        let s = read("1;5000,5;2000,25;101,2;ARBOL\n", None, None).unwrap();
        assert_eq!(s.points[0].p, Vec3::new(2000.25, 5000.5, 101.2));
    }

    #[test]
    fn bad_lines_are_reported_and_skipped_and_nothing_usable_is_an_error() {
        let s = read("1,10,20,3,A\nbroken line\n3,x,y,z,B\n4,11,21,4,C\n", None, Some(',')).unwrap();
        assert_eq!(s.points.len(), 2);
        assert_eq!(s.warnings.len(), 2);
        assert!(s.warnings[0].starts_with("line 2"), "{:?}", s.warnings);
        assert!(read("", None, None).is_err());
        assert!(read("a,b,c\nd,e,f\n", None, None).is_err());
    }

    #[test]
    fn hostile_numbers_are_refused_not_stored() {
        let s = read("1,1e999,5,3,A\n2,NaN,5,3,B\n3,1e13,5,3,C\n4,1,2,3,D\n", None, Some(',')).unwrap();
        assert_eq!(s.points.len(), 1);
        assert_eq!(s.warnings.len(), 3);
        assert!(Layout::parse("PNNE").is_err());
        assert!(Layout::parse("PZD").is_err());
        assert!(Layout::parse("PQE").is_err());
    }

    #[test]
    fn writing_then_reading_keeps_the_points() {
        let pts = vec![pt("1", 2000.25, 5000.5, 101.2, "TREE, OAK"), pt("B2", -3.0, 4.125, 0.0, "say \"hi\"")];
        for (layout, delim) in [("PNEZD", ','), ("PENZD", '\t'), ("PXYZD", ';')] {
            let l = Layout::parse(layout).unwrap();
            let text = write(&pts, &l, delim, 3);
            let back = read(&text, Some(&l), Some(delim)).unwrap();
            assert_eq!(back.points, pts, "{layout} {delim:?}\n{text}");
        }
        assert_eq!(write(&pts[..1], &Layout::parse("PNEZD").unwrap(), ',', 3), "1,5000.5,2000.25,101.2,\"TREE, OAK\"\n");
    }

    #[test]
    fn a_byte_order_mark_and_crlf_line_ends_are_fine() {
        let s = read("\u{feff}1,10,20,3,A\r\n2,11,21,4,B\r\n", None, None).unwrap();
        assert_eq!(s.points.len(), 2);
        assert_eq!(s.points[1].description, "B");
    }
}
