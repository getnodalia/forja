//! `make_sheet`: a sheet to print, in one call.
//!
//! The sheet has its frame and title block (ISO 5457 margins, an ISO 7200 block 180 mm wide), and
//! locked viewports that show the drawing at true scale, each with its title. Everything on it is
//! ordinary objects on ordinary layers, for the person to change.

use forja_geom::{Bounds2, Vec2};
use serde_json::{Value, json};

use crate::Cad;
use crate::args;
use crate::setup::unit_mm;

/// Margins of the frame, in millimetres: the binding edge, and the others.
const BINDING: f64 = 20.0;
const EDGE: f64 = 10.0;
/// The title block.
const BLOCK_WIDTH: f64 = 180.0;
const BLOCK_HEIGHT: f64 = 36.0;
/// Between views, and between a view and its title.
const GAP: f64 = 8.0;
const CAPTION: f64 = 9.0;
/// Most views on a sheet.
const MAX_VIEWS: usize = 12;
/// Scales a drawing is printed at, largest first.
const SCALES: [f64; 24] = [
    0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 75.0, 100.0, 125.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0,
    25000.0, 50000.0,
];

const FRAME_LAYER: &str = "SHEET";
const VIEW_LAYER: &str = "VIEWPORTS";

struct View {
    window: Bounds2,
    scale: Option<f64>,
    title: String,
}

/// Where a view goes on the paper, in millimetres.
struct Place {
    area: Bounds2,
    caption: bool,
}

/// The largest usual scale at which `size` (drawing units, `mm` each) fits in `area`.
fn fitting(size: Vec2, mm: f64, area: &Bounds2) -> Option<f64> {
    SCALES.iter().copied().find(|n| fits(size, mm, area, *n))
}

fn fits(size: Vec2, mm: f64, area: &Bounds2, n: f64) -> bool {
    size.x * mm / n <= area.width() + 1e-6 && size.y * mm / n <= area.height() + 1e-6
}

/// Splits `area` into a grid for `count` views, the first at the top left.
fn grid(area: &Bounds2, count: usize, captions: &[bool]) -> Vec<Place> {
    let wide = area.width() >= area.height();
    let mut across = 1usize;
    while across * across < count {
        across += 1;
    }
    let down = count.div_ceil(across);
    let (cols, rows) = if wide { (across, down) } else { (down, across) };
    let (c, r) = (cols as f64, rows as f64);
    let w = (area.width() - GAP * (c - 1.0)) / c;
    let h = (area.height() - GAP * (r - 1.0)) / r;
    (0..count)
        .map(|i| {
            let caption = captions.get(i).copied().unwrap_or(false);
            let x = area.min.x + (i % cols) as f64 * (w + GAP);
            let y = area.max.y - (i / cols) as f64 * (h + GAP);
            let foot = if caption { CAPTION } else { 0.0 };
            Place { area: Bounds2::new(Vec2::new(x, y - h + foot), Vec2::new(x + w, y)), caption }
        })
        .collect()
}

/// The title block's own words.
struct Words {
    project: &'static str,
    author: &'static str,
    checked: &'static str,
    date: &'static str,
    scale: &'static str,
    sheet: &'static str,
    paper: &'static str,
}

const ENGLISH: Words =
    Words { project: "Project", author: "Drawn by", checked: "Checked by", date: "Date", scale: "Scale", sheet: "Sheet", paper: "Size" };
const SPANISH: Words =
    Words {
        project: "Proyecto", author: "Dibujado por", checked: "Revisado por", date: "Fecha", scale: "Escala", sheet: "Lámina", paper: "Formato"
    };

impl Cad<'_> {
    pub(crate) fn make_sheet(&mut self, input: &Value) -> Result<Value, String> {
        let name =
            args::text(input, "name")?.map(str::trim).filter(|n| !n.is_empty()).ok_or("`name` is missing: what the sheet's tab says")?.to_string();
        let paper = args::text(input, "paper")?.unwrap_or("A3").to_string();
        let landscape = input.get("landscape").and_then(Value::as_bool).unwrap_or(true);
        let views = self.views(input)?;
        self.drop_blank_layouts(&name)?;
        self.exec("layout.new", &json!({"name": name, "viewport": false}))?;
        self.exec("pagesetup", &json!({"layout": name, "paper": paper, "landscape": landscape, "margins": [5, 5, 5, 5]}))?;
        let was = self.current_layer()?;
        let from = self.session.state().map_err(|e| e.to_string())?.space.clone();
        self.sheet_layers()?;
        let d = self.session.doc().map_err(|e| e.to_string())?;
        let mm = unit_mm(d);
        let sheet = forja_render::sheet(d, &name).ok_or("the sheet could not be laid out")?;
        // Everything below is in millimetres; `unit` turns it into the sheet's own units.
        let unit = 1.0 / sheet.unit_mm;
        let origin = sheet.origin / unit;
        let size = sheet.size / unit;
        let frame = Bounds2::new(origin + Vec2::new(BINDING, EDGE), origin + size - Vec2::new(EDGE, EDGE));
        if frame.width() < BLOCK_WIDTH + 1.0 || frame.height() < BLOCK_HEIGHT * 2.0 {
            return Err(format!("{paper} is too small for the title block: use A4 landscape or larger"));
        }
        let room = Bounds2::new(frame.min + Vec2::new(GAP, BLOCK_HEIGHT + GAP), frame.max - Vec2::new(GAP, GAP));
        let captions: Vec<bool> = views.iter().map(|v| !v.title.is_empty()).collect();
        self.exec("layout.set", &json!({"name": name}))?;
        let mut placed = Vec::new();
        for (v, place) in views.iter().zip(grid(&room, views.len(), &captions)) {
            placed.push(self.place_view(&name, v, &place, mm, unit)?);
        }
        let scales: Vec<&str> = placed.iter().filter_map(|p| p.get("scale").and_then(Value::as_str)).collect();
        let first = scales.first().copied().unwrap_or("").to_string();
        let shown = if scales.iter().all(|s| *s == first) { first } else { scales.join(", ") };
        self.title_block(input, &frame, &shown, &paper, unit)?;
        self.switch_layer(&was)?;
        let back = match &from {
            forja_doc::Space::Model => "Model".to_string(),
            forja_doc::Space::Paper(p) => p.clone(),
        };
        self.exec("layout.set", &json!({"name": back}))?;
        Ok(json!({"sheet": name, "paper": paper, "views": placed, "note": "Look at it with view_drawing and its `sheet`."}))
    }

    fn views(&mut self, input: &Value) -> Result<Vec<View>, String> {
        let d = self.session.doc().map_err(|e| e.to_string())?;
        let all = d.extents(&forja_doc::Space::Model);
        let given = input.get("views").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        if given.len() > MAX_VIEWS {
            return Err(format!("{} views are too many for a sheet; the most is {MAX_VIEWS}", given.len()));
        }
        let scale = |v: &Value| v.get("scale").filter(|s| !s.is_null()).map(args::scale).transpose();
        let whole = || if all.is_empty() { Err("the drawing is empty: draw before making its sheet".to_string()) } else { Ok(all) };
        if given.is_empty() {
            return Ok(vec![View { window: whole()?, scale: scale(input)?, title: String::new() }]);
        }
        given
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let read = || -> Result<View, String> {
                    let window = match args::window(v, "window")? {
                        Some(w) => w,
                        None => whole()?,
                    };
                    let own = scale(v)?;
                    Ok(View {
                        window,
                        scale: if own.is_some() { own } else { scale(input)? },
                        title: args::text(v, "title")?.unwrap_or("").to_string(),
                    })
                };
                read().map_err(|e| format!("View {}: {e}", i + 1))
            })
            .collect()
    }

    /// A new drawing comes with layouts nobody used: the first sheet takes their place.
    fn drop_blank_layouts(&mut self, name: &str) -> Result<(), String> {
        let d = self.session.doc().map_err(|e| e.to_string())?;
        if let Some(l) = d.layout(name)
            && !l.entities.is_empty()
        {
            return Err(format!("there is already a sheet called `{name}`: choose another name, or delete it with layout.delete"));
        }
        let blank: Vec<String> = d.layouts.iter().filter(|l| l.entities.is_empty()).map(|l| l.name.clone()).collect();
        let front = self.session.state().map_err(|e| e.to_string())?.space.clone();
        for l in blank {
            if front.layout() == Some(l.as_str()) {
                self.exec("layout.set", &json!({"name": "Model"}))?;
            }
            // The last layout stays: a drawing always has one.
            let _ = self.exec("layout.delete", &json!({"name": l}));
        }
        Ok(())
    }

    fn sheet_layers(&mut self) -> Result<(), String> {
        for (name, plot) in [(FRAME_LAYER, true), (VIEW_LAYER, false)] {
            if self.session.doc().map_err(|e| e.to_string())?.layer(name).is_none() {
                self.exec("layer.new", &json!({"name": name, "color": if plot { 7 } else { 8 }}))?;
                self.exec("layer.set", &json!({"name": name, "plot": plot}))?;
            }
        }
        Ok(())
    }

    fn place_view(&mut self, sheet: &str, v: &View, place: &Place, mm: f64, unit: f64) -> Result<Value, String> {
        let size = Vec2::new(v.window.width(), v.window.height());
        let what = if v.title.is_empty() { "the view".to_string() } else { format!("`{}`", v.title) };
        let best = fitting(size, mm, &place.area).ok_or_else(|| format!("{what} does not fit on this paper at any usual scale"))?;
        let n = v.scale.unwrap_or(best);
        if !fits(size, mm, &place.area, n) {
            return Err(format!(
                "{what} does not fit at {}: the largest scale that does on this paper is {}. Use that, a larger paper or more sheets",
                args::scale_name(n),
                args::scale_name(best)
            ));
        }
        // The viewport is as large as what it shows, with a little air, inside its cell.
        let half = Vec2::new((size.x * mm / n + 6.0).min(place.area.width()), (size.y * mm / n + 6.0).min(place.area.height())) / 2.0;
        let c = place.area.center();
        let (p1, p2) = ((c - half) * unit, (c + half) * unit);
        self.switch_layer(VIEW_LAYER)?;
        let made = self.exec("mview", &json!({"layout": sheet, "p1": [p1.x, p1.y], "p2": [p2.x, p2.y]}))?;
        let handle = made.pointer("/viewports/0").and_then(Value::as_str).ok_or("the view could not be made")?.to_string();
        let mid = v.window.center();
        self.exec("viewport.set", &json!({"handle": handle, "scale": mm / n * unit, "center": [mid.x, mid.y], "locked": true}))?;
        if place.caption {
            self.switch_layer(FRAME_LAYER)?;
            let at = Vec2::new(c.x, c.y - half.y - 5.5);
            let text = format!("{}   {}", v.title, args::scale_name(n));
            self.paper_text(at, &text, 3.5, "MC", unit)?;
        }
        Ok(json!({"title": v.title, "scale": args::scale_name(n), "viewport": handle}))
    }

    fn paper_text(&mut self, at: Vec2, text: &str, height: f64, justify: &str, unit: f64) -> Result<(), String> {
        let at = at * unit;
        self.exec("text", &json!({"at": [at.x, at.y], "text": text, "height": height * unit, "justify": justify})).map(|_| ())
    }

    fn paper_line(&mut self, a: Vec2, b: Vec2, width: f64, unit: f64) -> Result<(), String> {
        let (a, b) = (a * unit, b * unit);
        self.exec("pline", &json!({"vertices": [[a.x, a.y], [b.x, b.y]], "width": width * unit})).map(|_| ())
    }

    fn paper_rect(&mut self, b: &Bounds2, width: f64, unit: f64) -> Result<(), String> {
        let (a, c) = (b.min * unit, b.max * unit);
        self.exec("pline", &json!({"vertices": [[a.x, a.y], [c.x, a.y], [c.x, c.y], [a.x, c.y]], "closed": true, "width": width * unit})).map(|_| ())
    }

    fn title_block(&mut self, input: &Value, frame: &Bounds2, scale: &str, paper: &str, unit: f64) -> Result<(), String> {
        let empty = json!({});
        let b = input.get("title_block").filter(|v| v.is_object()).unwrap_or(&empty);
        let get = |k: &str| args::text(b, k).map(|t| t.unwrap_or("").trim().to_string());
        let words = if args::text(input, "language")?.is_some_and(|l| l.to_ascii_lowercase().starts_with("es")) { &SPANISH } else { &ENGLISH };
        self.switch_layer(FRAME_LAYER)?;
        self.paper_rect(frame, 0.7, unit)?;
        let o = Vec2::new(frame.max.x - BLOCK_WIDTH, frame.min.y);
        let at = |x: f64, y: f64| o + Vec2::new(x, y);
        self.paper_line(at(0.0, 0.0), at(0.0, BLOCK_HEIGHT), 0.5, unit)?;
        self.paper_line(at(0.0, BLOCK_HEIGHT), at(BLOCK_WIDTH, BLOCK_HEIGHT), 0.5, unit)?;
        // Two columns of small boxes at the left, the title at the right, a row along the foot.
        for (x0, y0, x1, y1) in [
            (55.0, 0.0, 55.0, BLOCK_HEIGHT),
            (0.0, 24.0, 55.0, 24.0),
            (0.0, 12.0, BLOCK_WIDTH, 12.0),
            (100.0, 0.0, 100.0, 12.0),
            (130.0, 0.0, 130.0, 12.0),
        ] {
            self.paper_line(at(x0, y0), at(x1, y1), 0.25, unit)?;
        }
        let boxes = [
            (0.0, 24.0, 55.0, words.author, get("author")?),
            (0.0, 12.0, 55.0, words.checked, get("checked_by")?),
            (0.0, 0.0, 55.0, words.date, get("date")?),
            (55.0, 0.0, 45.0, words.scale, scale.to_string()),
            (100.0, 0.0, 30.0, words.paper, paper.to_string()),
            (130.0, 0.0, 50.0, words.sheet, get("number")?),
        ];
        for (x, y, w, label, value) in boxes {
            self.paper_text(at(x + 1.5, y + 8.6), label, 1.8, "L", unit)?;
            self.fitted(at(x + 1.5, y + 2.6), &value, 3.0, w - 3.0, unit)?;
        }
        self.paper_text(at(56.5, BLOCK_HEIGHT - 3.4), words.project, 1.8, "L", unit)?;
        self.fitted(at(56.5, BLOCK_HEIGHT - 8.6), &get("project")?, 3.5, BLOCK_WIDTH - 60.0, unit)?;
        self.fitted(at(56.5, 15.2), &get("title")?, 6.0, BLOCK_WIDTH - 60.0, unit)
    }

    /// A line of text in a box `width` wide: smaller when it is too long, and never under 1.8 mm.
    fn fitted(&mut self, at: Vec2, text: &str, height: f64, width: f64, unit: f64) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        // The drafting font is a little narrower than its height.
        let long = text.chars().count() as f64 * height * 0.95;
        let height = if long > width { (height * width / long).max(1.8) } else { height };
        self.paper_text(at, text, height, "L", unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(w: f64, h: f64) -> Bounds2 {
        Bounds2::new(Vec2::ZERO, Vec2::new(w, h))
    }

    #[test]
    fn a_view_takes_the_largest_scale_that_fits() {
        // A house of 12 x 9 m on an A3.
        assert_eq!(fitting(Vec2::new(12.0, 9.0), 1000.0, &area(370.0, 220.0)), Some(50.0));
        assert_eq!(fitting(Vec2::new(12_000.0, 9000.0), 1.0, &area(370.0, 220.0)), Some(50.0));
        // A part of 80 x 50 mm is drawn larger than it is.
        assert_eq!(fitting(Vec2::new(80.0, 50.0), 1.0, &area(370.0, 220.0)), Some(0.5));
        assert_eq!(fitting(Vec2::new(1e9, 1e9), 1000.0, &area(370.0, 220.0)), None);
    }

    #[test]
    fn views_share_the_sheet_without_touching() {
        for n in 1..=MAX_VIEWS {
            let places = grid(&area(370.0, 220.0), n, &vec![true; n]);
            assert_eq!(places.len(), n);
            for (i, a) in places.iter().enumerate() {
                assert!(a.area.width() > 0.0 && a.area.height() > 0.0);
                assert!(a.area.min.x >= -1e-9 && a.area.max.x <= 370.0 + 1e-9 && a.area.min.y >= -1e-9 && a.area.max.y <= 220.0 + 1e-9);
                for b in places.iter().skip(i + 1) {
                    let apart =
                        a.area.max.x <= b.area.min.x || b.area.max.x <= a.area.min.x || a.area.max.y <= b.area.min.y || b.area.max.y <= a.area.min.y;
                    assert!(apart);
                }
            }
        }
    }
}
