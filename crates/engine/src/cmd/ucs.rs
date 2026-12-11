//! UCS: the user coordinate system of a 2D drawing (origin and rotation about Z).
//!
//! Typed points, the polar angle of `@d<a` and the coordinate readout follow the current UCS; the
//! `*` forms, clicked points, snaps and everything stored in the drawing stay in world
//! coordinates. JSON points (`at`, `origin`, `x`, `y`) are world coordinates, as for every command.

use forja_doc::{EntityKind, HVal};
use forja_geom::Vec2;
use serde_json::{Value, json};

use super::curves::handle_param;
use super::{CommandSpec, bad, f64_req, has_doc, point_req, str_param};
use crate::ucs::CurrentUcs;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ucs", "UCS", run_ucs)
            .menu(&["Tools", "New UCS"])
            .params(
                "{option?: \"world\" (default)|\"origin\"|\"3point\"|\"z\"|\"object\"|\"previous\"|\"save\"|\"restore\"|\"delete\"|\"list\", \
                 at? (origin), origin?, x?, y? (3point: world points), angle? (z: degrees), handle? (object), name? (save, restore, delete)} \
                 → {name, origin, angle (degrees), saved}",
            )
            .enabled(has_doc)
            .noundo()
            .interactive(|_| Ok(Box::new(UcsM::default()))),
    ]
}

fn describe(s: &Session) -> Value {
    let saved: Vec<String> = s.doc().map(|d| d.ucss.iter().map(|u| u.name.clone()).collect()).unwrap_or_default();
    json!({
        "name": s.ucs().name.clone().unwrap_or_else(|| if s.ucs().is_world() { "World".into() } else { "Unnamed".into() }),
        "origin": [s.ucs().origin.x, s.ucs().origin.y],
        "angle": s.ucs().angle.to_degrees(),
        "saved": saved,
    })
}

/// Make `next` current, remembering the system it replaces, and record it in the header (UCSORG,
/// UCSXDIR, UCSYDIR, UCSNAME) so a saved drawing carries it.
pub(crate) fn set_current(s: &mut Session, next: CurrentUcs) -> Result<()> {
    let (origin, x, y) = next.axes();
    let name = next.name.clone().unwrap_or_default();
    let d = s.doc_mut()?;
    d.header.set("UCSORG", HVal::Point(origin));
    d.header.set("UCSXDIR", HVal::Point(x));
    d.header.set("UCSYDIR", HVal::Point(y));
    d.header.set("UCSNAME", HVal::Str(name));
    let state = s.state_mut()?;
    if next != state.ucs {
        state.ucs_previous = std::mem::replace(&mut state.ucs, next);
    }
    Ok(())
}

fn named(s: &Session, p: &Value, option: &str) -> Result<String> {
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad("ucs", format!("`name` is required for {option}")))?;
    s.doc()?;
    Ok(name.to_string())
}

fn run_ucs(s: &mut Session, p: &Value) -> Result<Value> {
    s.doc()?;
    let option = match p.get("option") {
        None | Some(Value::Null) => "world".to_string(),
        Some(Value::String(o)) => o.trim().to_ascii_lowercase(),
        Some(_) => return Err(bad("ucs", "`option` must be text")),
    };
    match option.as_str() {
        "world" | "w" => set_current(s, CurrentUcs::world())?,
        "origin" | "move" => {
            let at = point_req("ucs", p, "at")?;
            set_current(s, CurrentUcs { name: None, origin: at, angle: s.ucs().angle })?;
        }
        "z" | "rotate" => {
            let degrees = f64_req("ucs", p, "angle")?;
            set_current(s, CurrentUcs { name: None, origin: s.ucs().origin, angle: s.ucs().angle + degrees.to_radians() })?;
        }
        "3point" | "3p" => {
            let origin = point_req("ucs", p, "origin")?;
            let on_x = point_req("ucs", p, "x")?;
            let on_y = point_req("ucs", p, "y")?;
            set_current(s, CurrentUcs::from_three_points(origin, on_x, on_y).map_err(|m| bad("ucs", m))?)?;
        }
        "object" | "ob" => {
            let h = handle_param(p, "handle").ok_or_else(|| bad("ucs", "`handle` (an object) is required"))?;
            let next = from_object(s, h)?;
            set_current(s, next)?;
        }
        "previous" | "p" => {
            let back = s.state()?.ucs_previous.clone();
            set_current(s, back)?;
        }
        "save" | "s" => {
            let name = named(s, p, "save")?;
            let entry = s.ucs().to_saved(&name);
            let d = s.doc_mut()?;
            match d.ucss.iter_mut().find(|u| u.name.eq_ignore_ascii_case(&name)) {
                Some(slot) => *slot = entry,
                None => d.ucss.push(entry),
            }
            s.state_mut()?.ucs.name = Some(name);
        }
        "restore" | "r" => {
            let name = named(s, p, "restore")?;
            let saved = s
                .doc()?
                .ucss
                .iter()
                .find(|u| u.name.eq_ignore_ascii_case(&name))
                .cloned()
                .ok_or_else(|| bad("ucs", format!("no UCS named \"{name}\"")))?;
            set_current(s, CurrentUcs::from_saved(&saved).map_err(|m| bad("ucs", m))?)?;
        }
        "delete" | "d" => {
            let name = named(s, p, "delete")?;
            let d = s.doc_mut()?;
            let before = d.ucss.len();
            d.ucss.retain(|u| !u.name.eq_ignore_ascii_case(&name));
            if d.ucss.len() == before {
                return Err(bad("ucs", format!("no UCS named \"{name}\"")));
            }
        }
        "list" | "?" => {}
        "zaxis" | "face" | "x" | "y" | "view" | "named" => {
            return Err(bad(
                "ucs",
                format!("`{option}` is not supported: a 2D drawing keeps its UCS on the XY plane (use z, 3point, object, origin or world)"),
            ));
        }
        other => return Err(bad("ucs", format!("unknown option `{other}`"))),
    }
    Ok(describe(s))
}

/// The system an object defines: lines, polylines and arcs put the origin at their start and X
/// along their first direction; circles, text, blocks and points put it at their definition point
/// (text and blocks turn X with them).
fn from_object(s: &Session, h: forja_doc::Handle) -> Result<CurrentUcs> {
    let e = s.doc()?.entity(h).ok_or_else(|| bad("ucs", "that object does not exist"))?;
    let (origin, angle) = match &e.kind {
        EntityKind::Line(l) if l.a.xy().dist(l.b.xy()) > 1e-12 => (l.a.xy(), (l.b.xy() - l.a.xy()).angle()),
        EntityKind::LwPolyline(pl) => {
            let a = pl.vertices.first().ok_or_else(|| bad("ucs", "that polyline has no vertices"))?.p;
            let b = pl.vertices.get(1).map(|v| v.p).ok_or_else(|| bad("ucs", "that polyline has one vertex"))?;
            (a, (b - a).angle())
        }
        EntityKind::Arc(a) => (a.center.xy(), a.start),
        EntityKind::Circle(c) => (c.center.xy(), 0.0),
        EntityKind::Point(pt) => (pt.p.xy(), 0.0),
        EntityKind::Text(t) => (t.insert.xy(), t.rotation),
        EntityKind::Insert(i) => (i.insert.xy(), i.rotation),
        _ => return Err(bad("ucs", "that kind of object cannot define a UCS")),
    };
    if !origin.is_finite() || !angle.is_finite() {
        return Err(bad("ucs", "that object has no usable direction"));
    }
    Ok(CurrentUcs { name: None, origin, angle })
}

// ---------------- command line ----------------

#[derive(Default)]
enum Stage {
    #[default]
    Origin,
    /// A new origin is chosen: a point on the X axis (Enter keeps the current direction).
    XAxis(Vec2),
    /// A point on the positive Y side (Enter makes it perpendicular to X).
    YAxis(Vec2, Vec2),
    Angle,
    Name(&'static str),
    Object,
}

#[derive(Default)]
struct UcsM {
    stage: Stage,
}

impl Interactive for UcsM {
    fn name(&self) -> &'static str {
        "UCS"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.stage {
            Stage::Origin => Prompt::new("Specify origin of UCS or", Accept::POINT)
                .kw(&["OBject", "Previous", "Restore", "Save", "Delete", "World", "Z", "?"])
                .default("World"),
            Stage::XAxis(_) => Prompt::new("Specify point on X axis or", Accept::POINT).default("Accept"),
            Stage::YAxis(..) => Prompt::new("Specify point on the positive-Y portion of the UCS XY plane", Accept::POINT).default("Accept"),
            Stage::Angle => Prompt::new("Specify rotation angle about Z axis", Accept::NUMBER),
            Stage::Name(what) => Prompt::new(format!("Enter UCS name to {what}"), Accept::TEXT),
            Stage::Object => Prompt::new("Select object to align UCS", Accept::SELECT),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (&self.stage, i) {
            (_, Input::Cancel) => Ok(Step::Cancel),
            (Stage::Origin, Input::Enter) => finish(s, json!({"option": "world"})),
            (Stage::Origin, Input::Point(p)) => {
                self.stage = Stage::XAxis(p);
                Ok(Step::Continue)
            }
            (Stage::Origin, Input::Keyword(k) | Input::Text(k)) => {
                let k = k.trim().to_ascii_lowercase();
                match k.as_str() {
                    "w" | "world" => finish(s, json!({"option": "world"})),
                    "p" | "previous" => finish(s, json!({"option": "previous"})),
                    "?" => {
                        let r = describe(s);
                        s.echo(format!(
                            "Current UCS: {}. Saved: {}",
                            r["name"].as_str().unwrap_or(""),
                            r["saved"]
                                .as_array()
                                .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                                .filter(|j| !j.is_empty())
                                .unwrap_or_else(|| "(none)".into())
                        ));
                        Ok(Step::Done)
                    }
                    "z" => {
                        self.stage = Stage::Angle;
                        Ok(Step::Continue)
                    }
                    "r" | "restore" => {
                        self.stage = Stage::Name("restore");
                        Ok(Step::Continue)
                    }
                    "s" | "save" => {
                        self.stage = Stage::Name("save");
                        Ok(Step::Continue)
                    }
                    "d" | "delete" => {
                        self.stage = Stage::Name("delete");
                        Ok(Step::Continue)
                    }
                    "ob" | "object" => {
                        self.stage = Stage::Object;
                        Ok(Step::Continue)
                    }
                    _ => Ok(Step::Continue),
                }
            }
            (Stage::XAxis(o), Input::Enter) => {
                let o = *o;
                finish(s, json!({"option": "origin", "at": [o.x, o.y]}))
            }
            (Stage::XAxis(o), Input::Point(x)) => {
                self.stage = Stage::YAxis(*o, x);
                Ok(Step::Continue)
            }
            (Stage::YAxis(o, x), Input::Enter) => {
                // Perpendicular to X on the counterclockwise side.
                let y = *o + (*x - *o).perp();
                finish(s, json!({"option": "3point", "origin": [o.x, o.y], "x": [x.x, x.y], "y": [y.x, y.y]}))
            }
            (Stage::YAxis(o, x), Input::Point(y)) => finish(s, json!({"option": "3point", "origin": [o.x, o.y], "x": [x.x, x.y], "y": [y.x, y.y]})),
            (Stage::Angle, Input::Text(t)) => match crate::units::parse_angle(&t) {
                Some(a) => finish(s, json!({"option": "z", "angle": a.to_degrees()})),
                None => {
                    s.echo("Requires a numeric angle.");
                    Ok(Step::Continue)
                }
            },
            (Stage::Name(what), Input::Text(t)) => {
                let what = *what;
                finish(s, json!({"option": what, "name": t.trim()}))
            }
            (Stage::Object, Input::Pick(hs)) => match hs.first() {
                Some(h) => finish(s, json!({"option": "object", "handle": h.0})),
                None => Ok(Step::Continue),
            },
            _ => Ok(Step::Continue),
        }
    }
}

/// Run the collected option; an error is shown at the command line and ends the command.
fn finish(s: &mut Session, params: Value) -> Result<Step> {
    match run_ucs(s, &params) {
        Ok(r) => s.echo(format!(
            "UCS: {} ({:.4}, {:.4}) at {:.4}°",
            r["name"].as_str().unwrap_or(""),
            r["origin"][0].as_f64().unwrap_or(0.0),
            r["origin"][1].as_f64().unwrap_or(0.0),
            r["angle"].as_f64().unwrap_or(0.0)
        )),
        Err(e) => s.echo(e.to_string()),
    }
    Ok(Step::Done)
}
