//! Reading a tool's input: an agent's numbers are checked before they reach the drawing, and the
//! message says what was expected.

use forja_geom::{Bounds2, Vec2};
use serde_json::Value;

/// Coordinates beyond this are a mistake, not a drawing.
const FARTHEST: f64 = 1e12;

pub fn text<'v>(input: &'v Value, key: &str) -> Result<Option<&'v str>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("`{key}` must be text")),
    }
}

pub fn point(v: &Value, key: &str) -> Result<Vec2, String> {
    let wrong = || format!("`{key}` must be a point [x, y]");
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(wrong)?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|n| n.is_finite() && n.abs() <= FARTHEST);
    match (n(0), n(1)) {
        (Some(x), Some(y)) => Ok(Vec2::new(x, y)),
        _ => Err(wrong()),
    }
}

/// `[[x0, y0], [x1, y1]]`: two opposite corners of an area.
pub fn window(input: &Value, key: &str) -> Result<Option<Bounds2>, String> {
    let Some(v) = input.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let wrong = || format!("`{key}` must be two opposite corners [[x0, y0], [x1, y1]] around an area");
    let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(wrong)?;
    let corner = |i: usize| a.get(i).ok_or_else(wrong).and_then(|p| point(p, key).map_err(|_| wrong()));
    let b = Bounds2::new(corner(0)?, corner(1)?);
    if b.width() > 0.0 && b.height() > 0.0 { Ok(Some(b)) } else { Err(wrong()) }
}

/// The denominator of a drawing scale: 50 for `1:50`, 0.5 for `2:1`.
pub fn scale(v: &Value) -> Result<f64, String> {
    let wrong = || "`scale` must be a ratio such as \"1:50\" or \"2:1\"".to_string();
    let s = v.as_str().ok_or_else(wrong)?;
    let (paper, real) = s.split_once([':', '/']).ok_or_else(wrong)?;
    let n = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0 && *n <= 1e6);
    match (n(paper), n(real)) {
        (Some(p), Some(r)) => Ok(r / p),
        _ => Err(wrong()),
    }
}

/// How a scale is written: `1:50`, `2:1`.
pub fn scale_name(denominator: f64) -> String {
    let n = |v: f64| if (v - v.round()).abs() < 1e-6 { format!("{}", v.round()) } else { format!("{v:.2}") };
    if denominator >= 1.0 { format!("1:{}", n(denominator)) } else { format!("{}:1", n(1.0 / denominator)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scales_read_both_ways() {
        assert_eq!(scale(&json!("1:50")), Ok(50.0));
        assert_eq!(scale(&json!(" 2 : 1 ")), Ok(0.5));
        for bad in [json!("50"), json!(50), json!("1:0"), json!("-1:5"), json!("a:b"), json!("1:NaN"), Value::Null] {
            assert!(scale(&bad).is_err(), "{bad}");
        }
        assert_eq!(scale_name(50.0), "1:50");
        assert_eq!(scale_name(0.5), "2:1");
        assert_eq!(scale_name(2.5), "1:2.50");
    }

    #[test]
    fn windows_are_areas() {
        assert!(window(&json!({}), "window").is_ok_and(|w| w.is_none()));
        assert!(window(&json!({"window": [[4, 4], [0, 0]]}), "window").is_ok_and(|w| w.is_some_and(|w| w.width() == 4.0)));
        for bad in [json!([[0, 0]]), json!([[0, 0], [0, 5]]), json!([[0, 0], ["a", 1]]), json!([[0, 0], [1e300, 1]]), json!(3)] {
            assert!(window(&json!({"window": bad}), "window").is_err());
        }
    }
}
