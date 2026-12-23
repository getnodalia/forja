//! MVSETUP: prepares a sheet from one command. On a layout it makes viewports in rows and columns,
//! gives them a scale, lines their views up or turns them, and places a title block; in the Model
//! tab it draws the sheet's outline at a scale.

use std::sync::Arc;

use forja_doc::{Attrib, Block, Drawing, Entity, EntityKind, Handle, Space, Viewport};
use forja_geom::{Bounds2, Vec2};
use serde_json::{Value, json};

use super::super::blocks;
use super::super::curves::KW;
use super::super::helpers::{line, lwpoly, rect_vertices};
use super::super::machines::number;
use super::super::{CommandSpec, bad, find_command, point_param, size_param, str_param, targets};
use super::viewports::{new_viewport, next_viewport_id, pick_viewports, viewport_at, viewports_in};
use super::{printable, target_layout};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

const CMD: &str = "mvsetup";
/// Most viewports one array may have along a side.
const MAX_SIDE: f64 = 32.0;
/// Largest sheet side, in drawing units.
const MAX_SIZE: f64 = 1e7;
const UNITS: &[(&str, i64)] = &[("Scientific", 1), ("Decimal", 2), ("Engineering", 3), ("Architectural", 4), ("Metric", 2)];

/// The sheets a title block comes in: name, width and height in millimetres.
const SIZES: &[(&str, f64, f64)] = &[
    ("A4", 297.0, 210.0),
    ("A3", 420.0, 297.0),
    ("A2", 594.0, 420.0),
    ("A1", 841.0, 594.0),
    ("A0", 1189.0, 841.0),
    ("ANSI A", 279.4, 215.9),
    ("ANSI B", 431.8, 279.4),
    ("ANSI C", 558.8, 431.8),
    ("ANSI D", 863.6, 558.8),
    ("ANSI E", 1117.6, 863.6),
];

pub(super) fn spec() -> CommandSpec {
    CommandSpec::new(CMD, "Set Up Sheet", run)
        .menu(&["Tools", "Set Up Sheet"])
        .params(
            "{option: create|delete|scale|align|rotate|title|model, layout?, …}. create: p1?, p2? (default: the printable area), columns?, rows? (1-32), gapX?, gapY? → {viewports}; delete: handles; scale: handles?, paper, model (units); align: mode: horizontal|vertical|angled, base, point (on the sheet; the view under `point` pans), viewport?, distance? + angle? (degrees, angled); rotate: base, angle, viewport?; title: size: A4-A0|ANSI A-E, at? (default: the sheet's lower left corner), attribs?: {TITLE, DRAWN, CHECKED, DATE, SCALE, SHEET, REVISION} → {handle}; model (Model tab): units?: scientific|decimal|engineering|architectural|metric, scale, width, height → {handle}",
        )
        .interactive(|_| Ok(Box::new(MvsetupM::default())))
}

fn other(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let option = str_param(p, "option").unwrap_or_default().trim().to_ascii_lowercase();
    match option.as_str() {
        "create" => create(s, p),
        "delete" => delete(s, p),
        "scale" => scale(s, p),
        "align" => align(s, p),
        "rotate" => rotate(s, p),
        "title" => title(s, p),
        "model" => model_sheet(s, p),
        _ => Err(bad(CMD, "`option` must be create, delete, scale, align, rotate, title or model")),
    }
}

/// `columns` or `rows`: a whole number from 1 to [`MAX_SIDE`].
fn count(p: &Value, key: &str) -> Result<usize> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(1),
        Some(v) => v
            .as_f64()
            .filter(|n| n.fract() == 0.0 && (1.0..=MAX_SIDE).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| bad(CMD, format!("`{key}` must be a whole number from 1 to {MAX_SIDE}"))),
    }
}

/// The rectangles of `columns` by `rows` viewports filling `r`, `gap` apart, from the upper left.
fn grid(r: Bounds2, columns: usize, rows: usize, gap: Vec2) -> Option<Vec<Bounds2>> {
    let (nx, ny) = (columns as f64, rows as f64);
    let size = Vec2::new((r.width() - gap.x * (nx - 1.0)) / nx, (r.height() - gap.y * (ny - 1.0)) / ny);
    if !(size.x > 1e-6 && size.y > 1e-6 && size.is_finite()) {
        return None;
    }
    let cell = |i: usize| {
        let at = Vec2::new(r.min.x + (i % columns) as f64 * (size.x + gap.x), r.max.y - (i / columns) as f64 * (size.y + gap.y));
        Bounds2::new(Vec2::new(at.x, at.y - size.y), Vec2::new(at.x + size.x, at.y))
    };
    Some((0..columns * rows).map(cell).collect())
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let space = target_layout(s, CMD, p)?;
    let Space::Paper(name) = &space else { return Err(bad(CMD, "not a layout")) };
    let area = match (point_param(p, "p1"), point_param(p, "p2")) {
        (Some(a), Some(b)) => Bounds2::new(a, b),
        (None, None) => printable(s, name)?,
        _ => return Err(bad(CMD, "pass both `p1` and `p2`")),
    };
    if area.width() > MAX_SIZE || area.height() > MAX_SIZE {
        return Err(bad(CMD, "the viewports are too large"));
    }
    let gap = Vec2::new(size_param(CMD, p, "gapX", true)?.unwrap_or(0.0), size_param(CMD, p, "gapY", true)?.unwrap_or(0.0));
    let cells = grid(area, count(p, "columns")?, count(p, "rows")?, gap).ok_or_else(|| bad(CMD, "the viewports would have no area"))?;
    let common = s.current_common();
    let d = s.doc_mut()?;
    let mut made = Vec::new();
    for r in cells {
        let v = new_viewport(d, r, next_viewport_id(d));
        made.push(d.add(&space, common.clone(), EntityKind::Viewport(v))?.hex());
    }
    Ok(json!({ "viewports": made }))
}

/// The viewports named by `handles`, or selected.
fn chosen(s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let space = target_layout(s, CMD, p)?;
    let hs = viewports_in(s.doc()?, &space, &targets(s, p)?);
    if hs.is_empty() { Err(bad(CMD, "no viewport given (pass `handles` or select viewports)")) } else { Ok(hs) }
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = chosen(s, p)?;
    let ids: Vec<String> = hs.iter().map(|h| h.hex()).collect();
    let erase = find_command("erase").ok_or_else(|| EngineError::UnknownCommand("erase".into()))?;
    (erase.run)(s, &json!({ "handles": ids }))?;
    Ok(json!({ "deleted": ids }))
}

/// Changes the views of viewports; a locked one is refused before any changes.
fn change_views(s: &mut Session, hs: &[Handle], f: impl Fn(&mut Viewport)) -> Result<Value> {
    let d = s.doc_mut()?;
    let usable = |v: &Viewport| v.view_center.is_finite() && v.view_height.is_finite() && v.view_height > 0.0 && v.twist.is_finite();
    let mut changed = Vec::new();
    for h in hs {
        let Some(EntityKind::Viewport(v)) = d.entity(*h).map(|e| &e.kind) else { return Err(bad(CMD, format!("{} is not a viewport", h.hex()))) };
        if v.locked {
            return Err(bad(CMD, format!("viewport {} is locked", h.hex())));
        }
        let mut v = v.clone();
        f(&mut v);
        if !usable(&v) {
            return Err(bad(CMD, "the view would be out of range"));
        }
        changed.push((*h, v));
    }
    for (h, v) in changed {
        d.modify_entity(h, |e| e.kind = EntityKind::Viewport(v))?;
    }
    Ok(json!({ "viewports": hs.iter().map(|h| h.hex()).collect::<Vec<_>>() }))
}

fn scale(s: &mut Session, p: &Value) -> Result<Value> {
    let unit = |key: &str| size_param(CMD, p, key, false).map(|v| v.unwrap_or(1.0));
    let k = unit("model")? / unit("paper")?;
    let hs = chosen(s, p)?;
    change_views(s, &hs, |v| v.view_height = v.height * k)
}

/// The viewport a view option acts on: `viewport`, or the one under `at`.
fn viewport_for(s: &Session, p: &Value, at: Vec2) -> Result<Handle> {
    match p.get("viewport") {
        None | Some(Value::Null) => viewport_at(s, at).ok_or_else(|| bad(CMD, "no viewport found there")),
        Some(v) => {
            let h = super::super::curves::handle_value(v).ok_or_else(|| bad(CMD, "`viewport` must be a viewport's handle"))?;
            viewports_in(s.doc()?, &target_layout(s, CMD, p)?, &[h])
                .first()
                .copied()
                .ok_or_else(|| bad(CMD, "`viewport` is not a viewport in this layout"))
        }
    }
}

fn sheet_point(p: &Value, key: &str) -> Result<Vec2> {
    point_param(p, key).ok_or_else(|| bad(CMD, format!("`{key}` ([x, y] on the sheet) is required")))
}

fn degrees(p: &Value, key: &str) -> Result<f64> {
    p.get(key)
        .and_then(Value::as_f64)
        .filter(|a| a.is_finite())
        .map(f64::to_radians)
        .ok_or_else(|| bad(CMD, format!("`{key}` (degrees) is required")))
}

/// Pans the view under `point` so what it shows there lands level with, above, or at a distance
/// and an angle from `base`.
fn align(s: &mut Session, p: &Value) -> Result<Value> {
    let (base, point) = (sheet_point(p, "base")?, sheet_point(p, "point")?);
    let to = match str_param(p, "mode").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "horizontal" => Vec2::new(point.x, base.y),
        "vertical" => Vec2::new(base.x, point.y),
        "angled" => {
            let far = size_param(CMD, p, "distance", true)?.ok_or_else(|| bad(CMD, "`distance` is required"))?;
            let a = degrees(p, "angle")?;
            base + Vec2::new(a.cos(), a.sin()) * far
        }
        _ => return Err(bad(CMD, "`mode` must be horizontal, vertical or angled")),
    };
    let h = viewport_for(s, p, point)?;
    change_views(s, &[h], |v| v.view_center += v.paper_to_model(point) - v.paper_to_model(to))
}

/// Turns the view under `base` by `angle`, about what it shows there.
fn rotate(s: &mut Session, p: &Value) -> Result<Value> {
    let (base, angle) = (sheet_point(p, "base")?, degrees(p, "angle")?);
    let h = viewport_for(s, p, base)?;
    change_views(s, &[h], |v| {
        let seen = v.paper_to_model(base);
        v.twist = v.view_twist() + angle;
        v.view_center += seen - v.paper_to_model(base);
    })
}

/// The title block for a `w` by `h` sheet (millimetres), in units of `unit` millimetres: a frame,
/// wider on the binding side, and cells whose texts are attributes.
fn title_block(d: &mut Drawing, name: &str, size: (&str, f64, f64), unit: f64) -> Block {
    let (label, w, h) = size;
    let at = |x: f64, y: f64| Vec2::new(x, y) / unit;
    let mut b = Block::new(name);
    b.description = format!("Frame and title block, {label}");
    let mut add = |kind: EntityKind| {
        let e = Entity::new(d.new_handle(), kind);
        b.entities.push(e);
    };
    let frame = |a: Vec2, b: Vec2| lwpoly(rect_vertices(a, b), true);
    let (x1, y0) = (w - 10.0, 10.0);
    add(frame(Vec2::ZERO, at(w, h)));
    add(frame(at(20.0, y0), at(x1, h - 10.0)));
    let (bw, row) = (180.0, 14.0);
    let x0 = x1 - bw;
    add(frame(at(x0, y0), at(x1, y0 + 3.0 * row)));
    for r in [1.0, 2.0] {
        add(line(at(x0, y0 + r * row), at(x1, y0 + r * row)));
    }
    for c in [1.0, 2.0, 3.0] {
        add(line(at(x0 + c * bw / 4.0, y0), at(x0 + c * bw / 4.0, y0 + 2.0 * row)));
    }
    let cells = [
        ("TITLE", "Title", 0.0, 2.0),
        ("DRAWN", "Drawn by", 0.0, 1.0),
        ("CHECKED", "Checked by", 1.0, 1.0),
        ("DATE", "Date", 2.0, 1.0),
        ("SHEET", "Sheet", 3.0, 1.0),
        ("SCALE", "Scale", 0.0, 0.0),
        ("REVISION", "Revision", 1.0, 0.0),
        ("SIZE", "Sheet size", 2.0, 0.0),
    ];
    for (tag, prompt, c, r) in cells {
        let (x, y) = (x0 + c * bw / 4.0 + 2.0, y0 + r * row);
        add(crate::sample::text(at(x, y + 10.0), 2.0 / unit, tag));
        let EntityKind::Text(mut text) = crate::sample::text(at(x, y + 3.0), 4.0 / unit, "") else { continue };
        if tag == "SIZE" {
            text.value = label.into();
        }
        add(EntityKind::AttDef(Attrib {
            tag: tag.into(),
            text,
            invisible: false,
            constant: false,
            prompt: prompt.into(),
            props: Default::default(),
            multiline: None,
            modes: Default::default(),
        }));
    }
    b
}

fn sheet_size(name: &str) -> Option<(&'static str, f64, f64)> {
    let plain = |t: &str| t.split_whitespace().collect::<String>().to_ascii_uppercase();
    SIZES.iter().find(|s| plain(s.0) == plain(name)).copied()
}

fn title(s: &mut Session, p: &Value) -> Result<Value> {
    let space = target_layout(s, CMD, p)?;
    let Space::Paper(layout) = &space else { return Err(bad(CMD, "not a layout")) };
    if space != s.layout_space() {
        return Err(bad(CMD, "a title block goes on the current layout"));
    }
    let names = || SIZES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ");
    let size = str_param(p, "size").and_then(sheet_size).ok_or_else(|| bad(CMD, format!("`size` must be one of {}", names())))?;
    let values = p.get("attribs").and_then(Value::as_object).cloned().unwrap_or_default();
    let sheet = forja_render::sheet(s.doc()?, layout);
    let unit = sheet.as_ref().map(|sh| sh.unit_mm).filter(|u| u.is_finite() && *u > 0.0).unwrap_or(1.0);
    // By default on the sheet's own corner; the layout's origin is where its margins meet.
    let at = match p.get("at") {
        None | Some(Value::Null) => sheet.map(|sh| sh.origin).unwrap_or_default(),
        Some(_) => sheet_point(p, "at")?,
    };
    // Sheets in millimetres and in inches have blocks of their own.
    let name = if (unit - 1.0).abs() < 1e-9 { format!("Title Block {}", size.0) } else { format!("Title Block {} ({unit} mm)", size.0) };
    s.state_mut()?.mspace = None;
    let d = s.doc_mut()?;
    if d.block(&name).is_none() {
        let b = title_block(d, &name, size, unit);
        d.blocks.insert(name.clone(), Arc::new(b));
    }
    let h = blocks::insert(s, &name, at, 1.0, 0.0, &values)?;
    Ok(json!({ "handle": h.hex(), "block": name }))
}

/// The sheet's outline in model space, `scale` times its size on paper; the limits follow it.
fn model_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    if s.layout_space() != Space::Model {
        return Err(bad(CMD, "the `model` option works in the Model tab"));
    }
    let need = |key: &str| size_param(CMD, p, key, false)?.ok_or_else(|| bad(CMD, format!("`{key}` is required")));
    let corner = Vec2::new(need("width")?, need("height")?) * need("scale")?;
    if !(corner.is_finite() && corner.x <= MAX_SIZE && corner.y <= MAX_SIZE) {
        return Err(bad(CMD, "the sheet is too large"));
    }
    let units = match str_param(p, "units") {
        None => None,
        Some(u) => Some(UNITS.iter().find(|x| x.0.eq_ignore_ascii_case(u.trim())).ok_or_else(|| bad(CMD, "unknown `units`"))?.1),
    };
    let h = s.add_entity(lwpoly(rect_vertices(Vec2::ZERO, corner), true))?;
    let limits = find_command("limits").ok_or_else(|| EngineError::UnknownCommand("limits".into()))?;
    (limits.run)(s, &json!({ "min": [0, 0], "max": [corner.x, corner.y] }))?;
    if let Some(u) = units {
        s.doc_mut()?.header.set_i64("LUNITS", u);
    }
    s.zoom_extents()?;
    Ok(json!({ "handle": h.hex() }))
}

#[derive(Clone, Debug, Default)]
enum Stage {
    /// "Enable paper space?", in the Model tab.
    #[default]
    Paper,
    Units,
    /// The units, then the scale, width and height typed so far.
    Sheet(&'static str, Vec<f64>),
    Menu,
    Create,
    Layout,
    Corner(bool),
    Opposite(bool, Vec2),
    /// The area, then the columns, rows and gaps typed so far.
    Array(Bounds2, Vec<f64>),
    Select(Task, Vec<Handle>),
    Ratio(Vec<Handle>, Option<f64>),
    Align,
    Base(&'static str),
    Point(&'static str, Vec2),
    Distance(Vec2, Vec2),
    Angle(Vec2, Vec2, f64),
    Turn(Vec2),
    Title,
    /// Where the title block goes, when it was asked for.
    Size(Option<Vec2>),
    Origin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    Delete,
    Scale,
}

/// MVSETUP typed at the command line.
#[derive(Default)]
pub(super) struct MvsetupM {
    stage: Stage,
    /// The drawing before each thing done, for Undo.
    before: Vec<Arc<Drawing>>,
}

const SHEET_PROMPTS: [&str; 3] = ["Enter the scale factor", "Enter the paper width", "Enter the paper height"];
const ARRAY_PROMPTS: [(&str, &str); 4] = [
    ("Enter number of viewports in X direction", "1"),
    ("Enter number of viewports in Y direction", "1"),
    ("Specify distance between viewports in X direction", "0"),
    ("Specify distance between viewports in Y direction", "0"),
];

fn word(i: &Input) -> String {
    match i {
        Input::Keyword(k) | Input::Text(k) => k.trim().to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// A number typed, or `default` for Enter.
fn typed_number(i: &Input, default: Option<f64>) -> Result<f64> {
    match i {
        Input::Enter => default,
        Input::Text(t) | Input::Keyword(t) => number(t.trim()).or_else(|| crate::units::parse_distance(t.trim())),
        _ => None,
    }
    .filter(|n| n.is_finite())
    .ok_or_else(|| other("Requires a number."))
}

fn point_of(i: &Input) -> Result<Vec2> {
    match i {
        Input::Point(p) => Ok(*p),
        _ => Err(other("Point required.")),
    }
}

/// An engine refusal as a re-prompt message.
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        e => e,
    }
}

impl MvsetupM {
    /// Runs one thing the JSON form does, remembering the drawing for Undo.
    fn act(&mut self, s: &mut Session, p: Value) -> Result<Stage> {
        let before = s.state()?.doc.clone();
        run(s, &p).map_err(retry)?;
        self.before.push(before);
        Ok(Stage::Menu)
    }

    fn undo(&mut self, s: &mut Session) -> Result<()> {
        match self.before.pop() {
            Some(d) => s.state_mut()?.doc = d,
            None => s.echo("Everything has been undone."),
        }
        Ok(())
    }

    /// The stage after `i`; `None` ends the command.
    fn next(&mut self, s: &mut Session, stage: &Stage, i: &Input) -> Result<Option<Stage>> {
        let k = word(i);
        let enter = matches!(i, Input::Enter);
        let wrong = || other("Invalid option keyword.");
        Ok(Some(match stage {
            Stage::Paper if k == "no" || k == "n" => Stage::Units,
            Stage::Paper if enter || k == "yes" || k == "y" => {
                let name = super::prompts::current_layout(s).ok_or_else(|| other("The drawing has no layout."))?;
                let set = find_command("layout.set").ok_or_else(|| EngineError::UnknownCommand("layout.set".into()))?;
                (set.run)(s, &json!({ "name": name })).map_err(retry)?;
                Stage::Menu
            }
            Stage::Paper => return Err(wrong()),
            Stage::Units => {
                let u = UNITS.iter().find(|u| u.0.eq_ignore_ascii_case(&k)).ok_or_else(wrong)?;
                Stage::Sheet(u.0, Vec::new())
            }
            Stage::Sheet(units, typed) => {
                let mut typed = typed.clone();
                typed.push(typed_number(i, None).ok().filter(|n| *n > 0.0).ok_or_else(|| other("Requires a number above zero."))?);
                let [scale, width, height] = typed[..] else { return Ok(Some(Stage::Sheet(units, typed))) };
                run(s, &json!({ "option": "model", "units": units, "scale": scale, "width": width, "height": height })).map_err(retry)?;
                return Ok(None);
            }
            Stage::Menu => return self.menu(s, &k, enter),
            Stage::Create | Stage::Layout | Stage::Corner(_) | Stage::Opposite(..) | Stage::Array(..) => self.create(s, stage, i)?,
            Stage::Select(..) | Stage::Ratio(..) => self.viewports(s, stage, i)?,
            Stage::Align | Stage::Base(_) | Stage::Point(..) | Stage::Distance(..) | Stage::Angle(..) | Stage::Turn(_) => self.align(s, stage, i)?,
            Stage::Title | Stage::Size(_) | Stage::Origin => self.title(s, stage, i)?,
        }))
    }

    fn menu(&mut self, s: &mut Session, k: &str, enter: bool) -> Result<Option<Stage>> {
        Ok(Some(match k {
            "" if enter => return Ok(None),
            "align" | "a" => Stage::Align,
            "create" | "c" => Stage::Create,
            "scale" | "s" => Stage::Select(Task::Scale, Vec::new()),
            "title" | "t" => Stage::Title,
            "undo" | "u" => {
                self.undo(s)?;
                Stage::Menu
            }
            _ => return Err(other("Invalid option keyword.")),
        }))
    }

    fn create(&mut self, s: &mut Session, stage: &Stage, i: &Input) -> Result<Stage> {
        Ok(match (stage, word(i).as_str()) {
            (Stage::Create, "delete" | "d") => Stage::Select(Task::Delete, Vec::new()),
            (Stage::Create, "undo" | "u") => {
                self.undo(s)?;
                Stage::Menu
            }
            (Stage::Create, k) if matches!(i, Input::Enter) || matches!(k, "create" | "c") => {
                for l in ["Available layout options:", "0: None", "1: Single", "3: Array of Viewports"] {
                    s.echo(l);
                }
                Stage::Layout
            }
            (Stage::Layout, "0") => Stage::Menu,
            (Stage::Layout, "1" | "3") => Stage::Corner(word(i) == "3"),
            (Stage::Layout, "2") => {
                return Err(other(
                    "The standard engineering layout shows the model from the front, the side and a corner; viewports look at it from the top only.",
                ));
            }
            (Stage::Corner(array), _) => Stage::Opposite(*array, point_of(i)?),
            (Stage::Opposite(array, a), _) => {
                let b = point_of(i)?;
                if *array {
                    Stage::Array(Bounds2::new(*a, b), Vec::new())
                } else {
                    self.act(s, json!({ "option": "create", "p1": [a.x, a.y], "p2": [b.x, b.y] }))?
                }
            }
            (Stage::Array(r, typed), _) => {
                let mut typed = typed.clone();
                typed.push(typed_number(i, Some(if typed.len() < 2 { 1.0 } else { 0.0 }))?);
                let [columns, rows, x, y] = typed[..] else { return Ok(Stage::Array(*r, typed)) };
                // A count or a gap that can't be is asked again from the first one.
                self.act(
                    s,
                    json!({ "option": "create", "p1": [r.min.x, r.min.y], "p2": [r.max.x, r.max.y], "columns": columns, "rows": rows, "gapX": x, "gapY": y }),
                )
                .inspect_err(|_| self.stage = Stage::Array(*r, Vec::new()))?
            }
            _ => return Err(other("Invalid option keyword.")),
        })
    }

    fn viewports(&mut self, s: &mut Session, stage: &Stage, i: &Input) -> Result<Stage> {
        Ok(match stage {
            Stage::Select(task, picked) if matches!(i, Input::Enter) => match task {
                _ if picked.is_empty() => Stage::Menu,
                Task::Delete => self.act(s, json!({ "option": "delete", "handles": hexes(picked) }))?,
                Task::Scale => Stage::Ratio(picked.clone(), None),
            },
            Stage::Select(task, picked) => {
                let mut picked = picked.clone();
                pick_viewports(s, i, &mut picked);
                Stage::Select(*task, picked)
            }
            Stage::Ratio(hs, None) => Stage::Ratio(hs.clone(), Some(typed_number(i, Some(1.0))?)),
            Stage::Ratio(hs, Some(paper)) => {
                let model = typed_number(i, Some(1.0))?;
                self.act(s, json!({ "option": "scale", "handles": hexes(hs), "paper": paper, "model": model }))
                    .inspect_err(|_| self.stage = Stage::Ratio(hs.clone(), None))?
            }
            _ => Stage::Menu,
        })
    }

    fn align(&mut self, s: &mut Session, stage: &Stage, i: &Input) -> Result<Stage> {
        let act = |mode: &str, base: Vec2, point: Vec2, far: f64, angle: f64| json!({ "option": "align", "mode": mode, "base": [base.x, base.y], "point": [point.x, point.y], "distance": far, "angle": angle });
        Ok(match stage {
            Stage::Align => match word(i).as_str() {
                "angled" | "a" => Stage::Base("angled"),
                "horizontal" | "h" => Stage::Base("horizontal"),
                "vertical" | "v" => Stage::Base("vertical"),
                "rotate" | "r" => Stage::Base("rotate"),
                "undo" | "u" => {
                    self.undo(s)?;
                    Stage::Menu
                }
                _ if matches!(i, Input::Enter) => Stage::Menu,
                _ => return Err(other("Invalid option keyword.")),
            },
            Stage::Base("rotate") => {
                let p = point_of(i)?;
                viewport_at(s, p).ok_or_else(|| other("No viewport found there."))?;
                Stage::Turn(p)
            }
            Stage::Base(mode) => Stage::Point(mode, point_of(i)?),
            Stage::Point(mode, base) => {
                let p = point_of(i)?;
                viewport_at(s, p).ok_or_else(|| other("No viewport found there."))?;
                if *mode == "angled" { Stage::Distance(*base, p) } else { self.act(s, act(mode, *base, p, 0.0, 0.0))? }
            }
            Stage::Distance(base, p) => {
                let far = match i {
                    Input::Point(to) => (*to - *base).len(),
                    _ => typed_number(i, None)?,
                };
                Stage::Angle(*base, *p, far)
            }
            Stage::Angle(base, p, far) => {
                let a = angle_of(s, i, *base)?;
                self.act(s, act("angled", *base, *p, *far, a))?
            }
            Stage::Turn(base) => {
                let a = angle_of(s, i, *base)?;
                self.act(s, json!({ "option": "rotate", "base": [base.x, base.y], "angle": a }))?
            }
            _ => Stage::Menu,
        })
    }

    fn title(&mut self, s: &mut Session, stage: &Stage, i: &Input) -> Result<Stage> {
        Ok(match (stage, word(i).as_str()) {
            (Stage::Title, "delete" | "d") => Stage::Select(Task::Delete, Vec::new()),
            (Stage::Title, "origin" | "o") => Stage::Origin,
            (Stage::Title, "undo" | "u") => {
                self.undo(s)?;
                Stage::Menu
            }
            (Stage::Title, k) if matches!(i, Input::Enter) || matches!(k, "insert" | "i") => {
                s.echo("Available title blocks:");
                s.echo(SIZES.iter().map(|s| s.0).collect::<Vec<_>>().join(", "));
                Stage::Size(None)
            }
            (Stage::Origin, _) => Stage::Size(Some(point_of(i)?)),
            (Stage::Size(_), "") if matches!(i, Input::Enter) => Stage::Menu,
            (Stage::Size(at), k) => {
                let (name, ..) = sheet_size(k).ok_or_else(|| other("No title block has that name."))?;
                self.act(s, json!({ "option": "title", "size": name, "at": at.map(|p| [p.x, p.y]) }))?
            }
            _ => return Err(other("Invalid option keyword.")),
        })
    }
}

fn hexes(hs: &[Handle]) -> Vec<String> {
    hs.iter().map(|h| h.hex()).collect()
}

/// An angle in degrees: typed, or shown by a point from `base`.
fn angle_of(s: &Session, i: &Input, base: Vec2) -> Result<f64> {
    match i {
        Input::Point(p) => Some((*p - base).angle()),
        Input::Text(t) | Input::Keyword(t) => s.angle_settings().amount(t.trim()),
        _ => None,
    }
    .filter(|a| a.is_finite())
    .map(f64::to_degrees)
    .ok_or_else(|| other("Requires an angle."))
}

impl Interactive for MvsetupM {
    fn name(&self) -> &'static str {
        "MVSETUP"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if s.layout_space() != Space::Model {
            // It works on the sheet.
            s.state_mut()?.mspace = None;
            self.stage = Stage::Menu;
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match &self.stage {
            Stage::Paper => Prompt::new("Enable paper space?", KW).kw(&["No", "Yes"]).default("Yes"),
            Stage::Units => Prompt::new("Enter units type", KW).kw(&["Scientific", "Decimal", "Engineering", "Architectural", "Metric"]),
            Stage::Sheet(_, typed) => Prompt::new(SHEET_PROMPTS.get(typed.len()).copied().unwrap_or_default(), Accept::NUMBER),
            Stage::Menu => Prompt::new("Enter an option", KW).kw(&["Align", "Create", "Scale", "Title", "Undo"]),
            Stage::Create => Prompt::new("Enter option", KW).kw(&["Delete", "Create", "Undo"]).default("Create"),
            Stage::Layout => Prompt::new("Enter layout number to load", Accept::TEXT),
            Stage::Corner(_) => Prompt::new("Specify first corner of bounding area for viewports", Accept::POINT),
            Stage::Opposite(_, a) => Prompt::new("Specify opposite corner", Accept::POINT).corner(*a),
            Stage::Array(_, typed) => {
                let (text, default) = ARRAY_PROMPTS.get(typed.len()).copied().unwrap_or_default();
                Prompt::new(text, Accept::NUMBER).default(default)
            }
            Stage::Select(Task::Delete, _) => Prompt::new("Select the viewports to delete", Accept::POINT),
            Stage::Select(Task::Scale, _) => Prompt::new("Select the viewports to scale", Accept::POINT),
            Stage::Ratio(_, None) => Prompt::new("Enter the number of paper space units", Accept::NUMBER).default("1.0"),
            Stage::Ratio(..) => Prompt::new("Enter the number of model space units", Accept::NUMBER).default("1.0"),
            Stage::Align => Prompt::new("Enter an option", KW).kw(&["Angled", "Horizontal", "Vertical", "Rotate", "Undo"]),
            Stage::Base("rotate") => Prompt::new("Specify basepoint in the viewport with the view to be rotated", Accept::POINT),
            Stage::Base(_) => Prompt::new("Specify basepoint", Accept::POINT),
            Stage::Point(_, base) => Prompt::new("Specify point in viewport to be panned", Accept::POINT).base(*base),
            Stage::Distance(base, _) => Prompt::new("Specify distance from basepoint", Accept::POINT_OR_NUMBER).base(*base),
            Stage::Angle(base, ..) => Prompt::new("Specify angle from basepoint", Accept::POINT_OR_NUMBER).base(*base),
            Stage::Turn(base) => Prompt::new("Specify angle from basepoint", Accept::POINT_OR_NUMBER).base(*base),
            Stage::Title => Prompt::new("Enter title block option", KW).kw(&["Delete", "Origin", "Undo", "Insert"]).default("Insert"),
            Stage::Origin => Prompt::new("Specify new origin point for this sheet", Accept::POINT),
            Stage::Size(_) => Prompt::new("Enter name of title block to load", Accept::TEXT),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let stage = self.stage.clone();
        match self.next(s, &stage, &i)? {
            Some(next) => {
                self.stage = next;
                Ok(Step::Continue)
            }
            None => Ok(Step::Done),
        }
    }
    fn preview(&self, _s: &Session, c: Vec2) -> Vec<EntityKind> {
        match &self.stage {
            Stage::Opposite(_, a) => vec![lwpoly(rect_vertices(*a, c), true)],
            Stage::Array(r, _) => vec![lwpoly(rect_vertices(r.min, r.max), true)],
            Stage::Point(_, a) | Stage::Distance(a, _) | Stage::Angle(a, ..) | Stage::Turn(a) => vec![line(*a, c)],
            _ => Vec::new(),
        }
    }
}
