// SPDX-License-Identifier: MIT OR Apache-2.0
//! HP-GL plot files (`.plt`, `.hpgl`, `.hgl`) → Drawing: the vector commands AutoCAD, other CAD
//! programs and plotter drivers write.
//!
//! Read: `IN`, `DF` (reset), `SP` (pen), `PU`, `PD`, `PA`, `PR`, `CI` (circle), `AA` and `AR`
//! (arcs). Pen-down runs become LWPOLYLINEs, one layer and colour index per pen (`Pen 1`,
//! `Pen 2`…); a plotter unit is 0.025 mm, so the drawing is in millimetres. PCL and PJL
//! wrappers around the HP-GL/2 stream are skipped. Labels (`LB`), the polyline-encoded `PE`
//! command, fills and line types are not read: the read note counts what was left out.

use std::collections::BTreeMap;

use forja_color::Color;
use forja_doc::{Arc, Circle, Common, Drawing, EntityKind, Layer, LwPolyline, Space};
use forja_geom::{PolyVertex, Vec2, Vec3};

use crate::{IoError, Result};

/// Millimetres per plotter unit (HP-GL: 40 units to the millimetre).
const MM_PER_UNIT: f64 = 0.025;
/// Entities per file, and vertices over all of them.
const MAX_ENTITIES: usize = 1_000_000;
const MAX_VERTICES: usize = 10_000_000;
/// The largest coordinate magnitude kept (plotter units): a few kilometres of paper.
const MAX_COORD: f64 = 1.0e9;

struct Plot {
    drawing: Drawing,
    pen: u32,
    down: bool,
    relative: bool,
    at: Vec2,
    /// The pen-down run being drawn.
    run: Vec<Vec2>,
    entities: usize,
    vertices: usize,
    left_out: BTreeMap<&'static str, usize>,
}

impl Plot {
    fn new() -> Self {
        Plot {
            drawing: Drawing::new_metric(),
            pen: 1,
            down: false,
            relative: false,
            at: Vec2::new(0.0, 0.0),
            run: Vec::new(),
            entities: 0,
            vertices: 0,
            left_out: BTreeMap::new(),
        }
    }

    fn layer(&mut self) -> String {
        let name = format!("Pen {}", self.pen);
        if self.drawing.layer(&name).is_none() {
            let color = Color::Index(u8::try_from(self.pen.clamp(1, 255)).unwrap_or(7));
            self.drawing.layers.push(Layer { name: name.clone(), color, ..Layer::default() });
        }
        name
    }

    fn emit(&mut self, kind: EntityKind, vertices: usize) -> Result<()> {
        self.entities += 1;
        self.vertices = self.vertices.saturating_add(vertices);
        if self.entities > MAX_ENTITIES || self.vertices > MAX_VERTICES {
            return Err(IoError::Format("HP-GL: more geometry than Forja reads from one file".into()));
        }
        let common = Common { layer: self.layer(), ..Common::default() };
        self.drawing.add(&Space::Model, common, kind).map(|_| ()).map_err(|e| IoError::Format(e.to_string()))
    }

    fn mm(p: Vec2) -> Vec2 {
        Vec2::new(p.x * MM_PER_UNIT, p.y * MM_PER_UNIT)
    }

    /// End the pen-down run: a polyline when it has two points.
    fn flush(&mut self) -> Result<()> {
        let run = std::mem::take(&mut self.run);
        if run.len() >= 2 {
            let vertices: Vec<PolyVertex> = run.iter().map(|p| PolyVertex::new(Self::mm(*p))).collect();
            let n = vertices.len();
            self.emit(EntityKind::LwPolyline(LwPolyline { vertices, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false }), n)?;
        }
        Ok(())
    }

    fn move_to(&mut self, p: Vec2) -> Result<()> {
        if self.down {
            if self.run.is_empty() {
                self.run.push(self.at);
            }
            self.run.push(p);
        }
        self.at = p;
        Ok(())
    }

    fn target(&self, x: f64, y: f64) -> Vec2 {
        let p = if self.relative { Vec2::new(self.at.x + x, self.at.y + y) } else { Vec2::new(x, y) };
        Vec2::new(p.x.clamp(-MAX_COORD, MAX_COORD), p.y.clamp(-MAX_COORD, MAX_COORD))
    }

    fn coords(&mut self, args: &[f64]) -> Result<()> {
        for pair in args.chunks_exact(2) {
            if let [x, y] = pair {
                let p = self.target(*x, *y);
                self.move_to(p)?;
            }
        }
        Ok(())
    }

    /// `AA`/`AR`: an arc about `centre` from the current point, sweeping `sweep` degrees.
    fn arc(&mut self, centre: Vec2, sweep: f64) -> Result<()> {
        let (dx, dy) = (self.at.x - centre.x, self.at.y - centre.y);
        let radius = dx.hypot(dy);
        if radius.is_nan() || radius <= 0.0 || !sweep.is_finite() || sweep == 0.0 {
            return Ok(());
        }
        let sweep = sweep.clamp(-360.0, 360.0);
        let start = dy.atan2(dx);
        let end = start + sweep.to_radians();
        let at = Vec2::new(centre.x + radius * end.cos(), centre.y + radius * end.sin());
        if self.down {
            self.flush()?;
            let (a, b) = if sweep > 0.0 { (start, end) } else { (end, start) };
            let c = Self::mm(centre);
            self.emit(EntityKind::Arc(Arc { center: Vec3::new(c.x, c.y, 0.0), radius: radius * MM_PER_UNIT, start: a, end: b }), 1)?;
        }
        self.at = at;
        Ok(())
    }

    fn left_out(&mut self, what: &'static str) {
        *self.left_out.entry(what).or_default() += 1;
    }

    fn command(&mut self, mnemonic: &str, args: &[f64]) -> Result<()> {
        match mnemonic {
            "IN" | "DF" => {
                self.flush()?;
                self.down = false;
                self.relative = false;
            }
            "SP" => {
                self.flush()?;
                let pen = args.first().copied().filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0);
                // Pen 0 puts the pen away: nothing is drawn until another is picked.
                self.pen = pen as u32;
                if self.pen == 0 {
                    self.down = false;
                }
            }
            "PU" => {
                self.flush()?;
                self.down = false;
                self.coords(args)?;
            }
            "PD" => {
                self.down = self.pen != 0;
                if self.down && args.is_empty() && self.run.is_empty() {
                    self.run.push(self.at);
                }
                self.coords(args)?;
            }
            "PA" => {
                self.relative = false;
                self.coords(args)?;
            }
            "PR" => {
                self.relative = true;
                self.coords(args)?;
            }
            "CI" => {
                if let (Some(r), true) = (args.first().copied().filter(|r| r.is_finite() && *r > 0.0), self.down) {
                    let c = Self::mm(self.at);
                    self.emit(EntityKind::Circle(Circle { center: Vec3::new(c.x, c.y, 0.0), radius: r * MM_PER_UNIT }), 1)?;
                }
            }
            "AA" | "AR" => {
                if let [x, y, sweep, ..] = args {
                    let centre = if mnemonic == "AR" { Vec2::new(self.at.x + x, self.at.y + y) } else { Vec2::new(*x, *y) };
                    self.arc(centre, *sweep)?;
                }
            }
            "LB" => self.left_out("labels"),
            "PE" => self.left_out("polyline-encoded paths (PE)"),
            "FT" | "RA" | "RR" | "WG" | "EA" | "ER" | "EW" | "PM" | "EP" | "FP" => self.left_out("filled or edged shapes"),
            _ => {}
        }
        Ok(())
    }
}

/// Drop PCL and PJL escape sequences (`ESC % 0 B`, `ESC E`, `ESC % -12345 X`) from the stream.
fn strip_escapes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == 0x1b {
            i += 1;
            // A parameterised sequence: group character, then digits, then a final letter.
            if bytes.get(i).is_some_and(|c| matches!(c, b'%' | b'&' | b'*' | b'(' | b')')) {
                i += 1;
                while bytes.get(i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.')) {
                    i += 1;
                }
            }
            i += 1; // the final letter
            continue;
        }
        out.push(char::from(b));
        i += 1;
    }
    out
}

/// Read an HP-GL or HP-GL/2 plot file.
pub fn read(bytes: &[u8]) -> Result<Drawing> {
    let text = strip_escapes(bytes);
    let mut plot = Plot::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut commands = 0usize;
    while i < chars.len() {
        let c = chars.get(i).copied().unwrap_or(' ');
        if !c.is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let mnemonic: String = chars.get(i..i + 2).map(|m| m.iter().collect::<String>().to_ascii_uppercase()).unwrap_or_default();
        if mnemonic.len() < 2 {
            break;
        }
        i += 2;
        if mnemonic == "LB" || mnemonic == "PE" {
            // A label ends at ETX; PE data and anything else ends at `;`.
            let stop = if mnemonic == "LB" { '\u{3}' } else { ';' };
            while chars.get(i).is_some_and(|c| *c != stop) {
                i += 1;
            }
            i += 1;
            plot.command(&mnemonic, &[])?;
            continue;
        }
        let mut args = Vec::new();
        while let Some(&c) = chars.get(i) {
            if c == ';' || c.is_ascii_alphabetic() {
                break;
            }
            if c.is_ascii_digit() || matches!(c, '-' | '+' | '.') {
                let start = i;
                i += 1;
                while chars.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                    i += 1;
                }
                if let Ok(n) = chars[start..i].iter().collect::<String>().parse::<f64>() {
                    args.push(n);
                }
            } else {
                i += 1;
            }
        }
        commands += 1;
        plot.command(&mnemonic, &args)?;
    }
    plot.flush()?;
    if plot.entities == 0 {
        return Err(IoError::Format(if commands == 0 {
            "HP-GL: this file holds no HP-GL commands".into()
        } else {
            "HP-GL: the file draws nothing Forja reads".into()
        }));
    }
    let left_out: Vec<String> = plot.left_out.iter().map(|(k, n)| format!("{n} {k}")).collect();
    if !left_out.is_empty() {
        plot.drawing.read_notes.push(format!("HP-GL: Forja doesn't read these yet, so they were left out: {}", left_out.join(", ")));
    }
    Ok(plot.drawing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(d: &Drawing) -> Vec<EntityKind> {
        d.space(&Space::Model).into_iter().flat_map(|s| s.iter()).map(|e| e.kind.clone()).collect()
    }

    #[test]
    fn pen_down_runs_become_polylines_in_millimetres_on_pen_layers() {
        let d = read(b"IN;SP1;PU0,0;PD400,0,400,400;PU;SP2;PA800,800;PD1200,800;").unwrap();
        let k = kinds(&d);
        assert_eq!(k.len(), 2);
        let EntityKind::LwPolyline(p) = &k[0] else { panic!("{k:?}") };
        let xy: Vec<(f64, f64)> = p.vertices.iter().map(|v| (v.p.x, v.p.y)).collect();
        assert_eq!(xy, vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], "40 plotter units to the millimetre");
        assert!(d.layer("Pen 1").is_some() && d.layer("Pen 2").is_some());
    }

    #[test]
    fn relative_moves_circles_and_arcs() {
        let d = read(b"IN;SP1;PA400,400;PD;PR400,0,0,400;PU;PA0,0;PD;CI200;PU;PA400,0;PD;AA0,0,90;").unwrap();
        let k = kinds(&d);
        let EntityKind::LwPolyline(p) = &k[0] else { panic!("{k:?}") };
        assert_eq!(p.vertices.len(), 3);
        assert!(k.iter().any(|e| matches!(e, EntityKind::Circle(c) if (c.radius - 5.0).abs() < 1e-9)));
        let arc = k.iter().find_map(|e| if let EntityKind::Arc(a) = e { Some(a.clone()) } else { None }).expect("an arc");
        assert!((arc.radius - 10.0).abs() < 1e-9 && arc.start.abs() < 1e-9 && (arc.end - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn pcl_wrappers_are_skipped_labels_and_pe_are_counted_and_junk_is_an_error() {
        let mut file = b"\x1b%-12345X@PJL ENTER LANGUAGE=HPGL2\n\x1bE\x1b%0BIN;SP1;PU0,0;PD100,100;LBhi\x03PE<abc;".to_vec();
        file.extend(b"\x1b%0A");
        let d = read(&file).unwrap();
        assert_eq!(kinds(&d).len(), 1);
        assert!(d.read_notes.iter().any(|n| n.contains("1 labels") && n.contains("PE")), "{:?}", d.read_notes);
        assert!(read(b"hello world, not a plot").is_err());
        assert!(read(b"").is_err());
        for n in 0..file.len() {
            let _ = read(&file[..n]);
        }
        // A hostile coordinate is clamped, not trusted.
        assert!(read(b"IN;SP1;PU0,0;PD99999999999999999999,1;").is_ok());
    }
}
