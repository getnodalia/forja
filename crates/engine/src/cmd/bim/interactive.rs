// SPDX-License-Identifier: MIT OR Apache-2.0
//! The prompts of WALL, SLAB, COLUMN, BEAM and OPENING from a menu or the command line. Every
//! answer ends in the same function the JSON command runs, so a drawing made by clicking and one
//! made by a script are the same drawing.

use forja_bim::OpeningKind;
use forja_bim::geometry::{rectangle, wall_outline};
use forja_doc::{Circle, EntityKind, LwPolyline};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::{codec, metres_per_unit, run_beam, run_column, run_opening, run_slab, run_wall};
use crate::cmd::machines::number;
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Wall,
    Slab,
    Column,
    Beam,
    Opening,
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Thickness,
    Height,
    Size,
    Width,
}

/// Default column section, in metres.
const COLUMN_SIDE: f64 = 0.4;

pub struct Tool {
    mode: Mode,
    pts: Vec<Vec2>,
    thickness: Option<f64>,
    height: Option<f64>,
    size: Option<f64>,
    round: bool,
    width: Option<f64>,
    opening: OpeningKind,
    ask: Option<Ask>,
}

impl Tool {
    pub fn new(mode: Mode) -> Tool {
        Tool { mode, pts: Vec::new(), thickness: None, height: None, size: None, round: false, width: None, opening: OpeningKind::Door, ask: None }
    }

    fn k(s: &Session) -> f64 {
        metres_per_unit(s).unwrap_or(1.0)
    }

    fn side(&self, s: &Session) -> f64 {
        self.size.unwrap_or(COLUMN_SIDE / Self::k(s))
    }

    /// Parameters every command takes besides its geometry.
    fn extras(&self, mut p: Value) -> Value {
        for (key, v) in [("thickness", self.thickness), ("height", self.height)] {
            if let Some(v) = v {
                p[key] = json!(v);
            }
        }
        p
    }

    fn finish(&mut self, s: &mut Session) -> Result<Step> {
        let pts: Vec<Value> = self.pts.iter().map(|p| json!([p.x, p.y])).collect();
        match self.mode {
            Mode::Wall if self.pts.len() >= 2 => run_wall(s, &self.extras(json!({ "path": pts }))).map(|_| Step::Done),
            Mode::Slab if self.pts.len() >= 3 => {
                let mut p = json!({ "boundary": pts });
                if let Some(t) = self.thickness {
                    p["thickness"] = json!(t);
                }
                run_slab(s, &p).map(|_| Step::Done)
            }
            _ => Ok(Step::Done),
        }
    }

    fn place_opening(&mut self, s: &mut Session, at: Vec2) -> Result<()> {
        let (found, _) = codec::scan(s, None, None, &[])?;
        let mut best: Option<(f64, forja_doc::Handle)> = None;
        for f in found.iter().filter(|f| f.element.kind == forja_bim::Kind::Wall) {
            let Some(path) = f.element.axis() else { continue };
            let Some(along) = forja_bim::geometry::project_along(&path, at) else { continue };
            let Some((nearest, _)) = forja_bim::geometry::point_along(&path, along) else { continue };
            let d = nearest.dist(at);
            if d <= f.element.width() && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, f.handle));
            }
        }
        let (_, wall) = best.ok_or_else(|| EngineError::Other("There is no wall there: pick a point on a wall.".into()))?;
        let mut p = json!({ "wall": wall.hex(), "type": self.opening.name(), "at": [at.x, at.y] });
        for (key, v) in [("width", self.width), ("height", self.height)] {
            if let Some(v) = v {
                p[key] = json!(v);
            }
        }
        run_opening(s, &p).map(|_| ())
    }

    fn place_column(&mut self, s: &mut Session, at: Vec2) -> Result<()> {
        let side = self.side(s);
        let mut p =
            if self.round { json!({ "at": [at.x, at.y], "diameter": side }) } else { json!({ "at": [at.x, at.y], "width": side, "depth": side }) };
        if let Some(h) = self.height {
            p["height"] = json!(h);
        }
        run_column(s, &p).map(|_| ())
    }

    fn place_beam(&mut self, s: &mut Session, to: Vec2) -> Result<()> {
        let Some(from) = self.pts.first().copied() else { return Ok(()) };
        let mut p = json!({ "from": [from.x, from.y], "to": [to.x, to.y] });
        if let Some(w) = self.width {
            p["width"] = json!(w);
        }
        run_beam(s, &p).map(|_| ())
    }
}

fn poly(pts: Vec<Vec2>, closed: bool) -> EntityKind {
    EntityKind::LwPolyline(LwPolyline {
        vertices: pts.into_iter().map(PolyVertex::new).collect(),
        closed,
        const_width: 0.0,
        elevation: 0.0,
        plinegen: false,
    })
}

impl Interactive for Tool {
    fn name(&self) -> &'static str {
        match self.mode {
            Mode::Wall => "WALL",
            Mode::Slab => "SLAB",
            Mode::Column => "COLUMN",
            Mode::Beam => "BEAM",
            Mode::Opening => "OPENING",
        }
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let k = Self::k(s);
        match self.ask {
            Some(Ask::Thickness) => {
                return Prompt::new("Specify wall or slab thickness", Accept::NUMBER).default(format!("{:.4}", self.thickness.unwrap_or(0.2 / k)));
            }
            Some(Ask::Height) => return Prompt::new("Specify height", Accept::NUMBER).default(format!("{:.4}", self.height.unwrap_or(2.8 / k))),
            Some(Ask::Size) => return Prompt::new("Specify column side or diameter", Accept::NUMBER).default(format!("{:.4}", self.side(s))),
            Some(Ask::Width) => return Prompt::new("Specify width", Accept::NUMBER).default(format!("{:.4}", self.width.unwrap_or(0.3 / k))),
            None => {}
        }
        let last = self.pts.last().copied();
        match self.mode {
            Mode::Wall if self.pts.is_empty() => Prompt::new("Specify wall start point", Accept::POINT).kw(&["Thickness", "Height"]),
            Mode::Wall => Prompt::new("Specify next point", Accept::POINT).kw(&["Thickness", "Height", "Undo"]).base_opt(last),
            Mode::Slab if self.pts.is_empty() => Prompt::new("Specify first slab corner", Accept::POINT).kw(&["Thickness"]),
            Mode::Slab => Prompt::new("Specify next corner", Accept::POINT).kw(&["Thickness", "Undo"]).base_opt(last),
            Mode::Column => Prompt::new("Specify column centre", Accept::POINT).kw(&["Size", "Round", "Square", "Height"]),
            Mode::Beam if self.pts.is_empty() => Prompt::new("Specify beam start point", Accept::POINT).kw(&["Width"]),
            Mode::Beam => Prompt::new("Specify beam end point", Accept::POINT).kw(&["Width"]).base_opt(last),
            Mode::Opening => Prompt::new("Specify opening centre on a wall", Accept::POINT).kw(&["Door", "Window", "Void", "Width", "Height"]),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if let Some(ask) = self.ask {
            let value = match i {
                Input::Text(t) => Some(
                    number(&t).filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| EngineError::Other("Requires a distance above zero.".into()))?,
                ),
                Input::Enter => None,
                _ => return Ok(Step::Continue),
            };
            if let Some(v) = value {
                match ask {
                    Ask::Thickness => self.thickness = Some(v),
                    Ask::Height => self.height = Some(v),
                    Ask::Size => self.size = Some(v),
                    Ask::Width => self.width = Some(v),
                }
            }
            self.ask = None;
            return Ok(Step::Continue);
        }
        match i {
            Input::Point(p) => {
                match self.mode {
                    Mode::Wall | Mode::Slab => self.pts.push(p),
                    Mode::Column => self.place_column(s, p)?,
                    Mode::Opening => self.place_opening(s, p)?,
                    Mode::Beam => {
                        if self.pts.is_empty() {
                            self.pts.push(p);
                        } else {
                            self.place_beam(s, p)?;
                            self.pts.clear();
                        }
                    }
                }
                Ok(Step::Continue)
            }
            Input::Keyword(k) => {
                match k.as_str() {
                    "Thickness" => self.ask = Some(Ask::Thickness),
                    "Height" => self.ask = Some(Ask::Height),
                    "Size" => self.ask = Some(Ask::Size),
                    "Width" => self.ask = Some(Ask::Width),
                    "Round" => self.round = true,
                    "Square" => self.round = false,
                    "Door" => self.opening = OpeningKind::Door,
                    "Window" => self.opening = OpeningKind::Window,
                    "Void" => self.opening = OpeningKind::Void,
                    "Undo" => {
                        self.pts.pop();
                    }
                    _ => {}
                }
                Ok(Step::Continue)
            }
            Input::Enter => self.finish(s),
            Input::Cancel => Ok(Step::Cancel),
            _ => Err(EngineError::Other("Point or option keyword required.".into())),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let k = Self::k(s);
        let mut line: Vec<Vec2> = self.pts.clone();
        match self.mode {
            Mode::Wall => {
                if self.pts.is_empty() {
                    return Vec::new();
                }
                line.push(cursor);
                let t = self.thickness.unwrap_or(0.2 / k);
                match wall_outline(&line, t) {
                    Ok(outline) => vec![poly(outline, true), poly(line, false)],
                    Err(_) => vec![poly(line, false)],
                }
            }
            Mode::Slab => {
                if self.pts.is_empty() {
                    return Vec::new();
                }
                line.push(cursor);
                vec![poly(line.clone(), line.len() >= 3)]
            }
            Mode::Column => {
                let side = self.side(s);
                if self.round {
                    vec![EntityKind::Circle(Circle { center: Vec3::new(cursor.x, cursor.y, 0.0), radius: side / 2.0 })]
                } else {
                    vec![poly(rectangle(cursor, side, side, 0.0), true)]
                }
            }
            Mode::Beam => match self.pts.first() {
                Some(a) if a.dist(cursor) > 0.0 => {
                    let d = cursor - *a;
                    vec![poly(rectangle(a.mid(cursor), d.len(), self.width.unwrap_or(0.3 / k), d.angle()), true)]
                }
                _ => Vec::new(),
            },
            Mode::Opening => Vec::new(),
        }
    }
}
