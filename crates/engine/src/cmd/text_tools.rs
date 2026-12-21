//! SCALETEXT, JUSTIFYTEXT (Modify > Object) and TXTEXP (Additional Tools): change the size or the
//! justification of many texts at once without moving them, or turn text into the geometry it is
//! drawn with.
//!
//! JUSTIFYTEXT re-justifies single-line TEXT: the text stays exactly where it is drawn (its
//! baseline start is kept; the alignment point is recomputed from the text's width in its style's
//! font). SCALETEXT scales the text height about a base point: the text's own justification
//! point, or the Left, Center, Middle, Right or corner point of the text. TEXT and MTEXT are
//! handled; attribute texts are left alone.
//!
//! TXTEXP replaces TEXT and MTEXT by the strokes and glyph outlines the renderer draws them with:
//! lines and open polylines for stroke-font text, closed polylines for the outlines of TrueType
//! glyphs (the letters are outlines, not filled regions). Colour runs of MTEXT keep their colour.

use forja_doc::{Drawing, Entity, EntityKind, HAlign, Handle, LwPolyline, MText, Text, VAlign};
use forja_fonts::{Align, TextFont, TextParams};
use forja_geom::Vec2;
use serde_json::{Value, json};

use super::curves::{KW, handle_value, is_locked};
use super::machines::{OnOff, SelOutcome, SelectPhase, number};
use super::modify::explode_with;
use super::{CommandSpec, bad, size_param, str_param, targets};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

/// The widest scale step one SCALETEXT takes, either way: a factor outside this is a typo, and
/// would make a text too small or too large to draw.
const MAX_FACTOR: f64 = 1e6;
/// The tallest text SCALETEXT makes.
const MAX_HEIGHT: f64 = 1e9;

const JUSTIFY: [&str; 15] = ["Left", "Align", "Fit", "Center", "Middle", "Right", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"];
const BASES: [&str; 14] = ["Existing", "Left", "Center", "Middle", "Right", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("scaletext", "Scale Text", run_scaletext)
            .menu(&["Modify", "Object", "Scale Text"])
            .params(
                "{handles? (default the selection; TEXT and MTEXT), one of: factor (> 0) | height (new model height) | match (handle of a text whose height to take), \
                 base?: existing (default) | L|C|M|R|TL|TC|TR|ML|MC|MR|BL|BC|BR (the point of each text that stays where it is; aligned and fit text always keep their points)} \
                 → {handles}",
            )
            .interactive(|s| Ok(Box::new(ScaleM::new(s)))),
        CommandSpec::new("justifytext", "Justify Text", run_justifytext)
            .menu(&["Modify", "Object", "Justify Text"])
            .params("{handles? (default the selection; TEXT), justify: L|A|F|C|M|R|TL|TC|TR|ML|MC|MR|BL|BC|BR} → {handles}")
            .interactive(|s| Ok(Box::new(JustifyM::new(s)))),
        CommandSpec::new("txtexp", "Explode Text", run_txtexp)
            .menu(&["Tools", "Additional Tools", "Explode Text"])
            .params("{handles? (default the selection; TEXT and MTEXT)} → {handles: the lines and polylines made}")
            .interactive(|_| Ok(Box::new(TxtExpM::default()))),
        CommandSpec::new("qtext", "Quick Text", run_qtext)
            .menu(&["View", "Quick Text"])
            .params("{on: bool} (texts, attributes and dimension texts are drawn and plotted as their boxes: QTEXTMODE) → {on}")
            .transparent()
            .interactive(|_| Ok(Box::new(OnOff::new("qtext", "QTEXT", "Enter mode", |d| d.header.i64("QTEXTMODE", 0) != 0)))),
    ]
}

/// `qtext {on}`: QTEXTMODE, which the renderer follows and the drawing keeps.
fn run_qtext(s: &mut Session, p: &Value) -> Result<Value> {
    let on = p.get("on").and_then(Value::as_bool).ok_or_else(|| bad("qtext", "`on` (true or false) is required"))?;
    s.doc_mut()?.header.set_i64("QTEXTMODE", i64::from(on));
    Ok(json!({ "on": on }))
}

// ---------------- placement ----------------

/// A TEXT as it is drawn: its font, its placement with aligned and fit text resolved to the
/// rotation, height and width factor they draw with, and where its baseline starts.
struct Frame {
    font: TextFont,
    value: String,
    p: TextParams,
    start: Vec2,
    width: f64,
}

fn positive(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { 1.0 }
}

fn frame(d: &Drawing, t: &Text) -> Frame {
    let ts = d.text_style(&t.style).cloned().unwrap_or_default();
    let font = forja_render::style_font(&ts);
    let (h, v) = forja_render::text_align(t.halign, t.valign);
    let mut p = TextParams {
        insert: t.insert.xy(),
        align_pt: t.align_pt.map(|a| a.xy()),
        height: positive(t.height),
        rotation: if t.rotation.is_finite() { t.rotation } else { 0.0 },
        width_factor: t.width_factor,
        oblique: t.oblique,
        h,
        v,
        backwards: ts.backwards,
        upside_down: ts.upside_down,
    };
    let measure = |height: f64, wf: f64| forja_fonts::shape_line_dir(&font, &t.value, height, wf, t.oblique, Some(false)).width;
    let start = match (h, p.align_pt) {
        (Align::Aligned | Align::Fit, Some(p2)) => {
            // Placed as the renderer does: the two points give the direction and stretch the text.
            let len = p.insert.dist(p2);
            p.rotation = p.insert.angle_to(p2);
            let w = measure(p.height, p.width_factor);
            if w > 1e-12 && len > 1e-12 {
                if h == Align::Aligned {
                    p.height *= len / w;
                } else {
                    p.width_factor *= len / w;
                }
            }
            p.insert
        }
        _ => forja_fonts::baseline_start(&font, &t.value, &p),
    };
    let width = measure(p.height, p.width_factor);
    Frame { font, value: t.value.clone(), p, start, width: if width.is_finite() { width } else { 0.0 } }
}

/// Where a text justified `(h, v)` is placed by (its alignment point) when its baseline starts
/// at the frame's start.
fn anchor(f: &Frame, h: Align, v: VAlign) -> Vec2 {
    let at_origin = TextParams { insert: Vec2::ZERO, align_pt: Some(Vec2::ZERO), h, v: forja_v(v), ..f.p };
    f.start - forja_fonts::baseline_start(&f.font, &f.value, &at_origin)
}

fn forja_v(v: VAlign) -> forja_fonts::VAlign {
    forja_render::text_align(HAlign::Left, v).1
}

fn is_left_baseline(h: HAlign, v: VAlign) -> bool {
    h == HAlign::Left && v == VAlign::Baseline
}

/// `t` justified `(ha, va)`, drawn exactly where it is now.
fn justified(d: &Drawing, t: &Text, (ha, va): (HAlign, VAlign)) -> Text {
    let f = frame(d, t);
    let z = t.insert.z;
    let mut n = t.clone();
    // What aligned and fit text stretch to becomes its own height, width factor and rotation.
    n.height = f.p.height;
    n.width_factor = f.p.width_factor;
    n.rotation = f.p.rotation;
    n.halign = ha;
    if matches!(ha, HAlign::Aligned | HAlign::Fit) {
        let along = if f.p.backwards { -f.width } else { f.width };
        n.valign = VAlign::Baseline;
        n.insert = f.start.to3(z);
        n.align_pt = Some((f.start + Vec2::new(along, 0.0).rotate(f.p.rotation)).to3(z));
    } else {
        n.valign = va;
        let a = anchor(&f, forja_render::text_align(ha, va).0, va).to3(z);
        n.insert = a;
        n.align_pt = (!is_left_baseline(ha, va)).then_some(a);
    }
    n
}

/// `t` with its height multiplied by `factor`. Its alignment point stays where it is, or with a
/// `base` the point of the text that is `base` does (aligned and fit text keep their points:
/// aligned grows from its start point, fit gets taller).
fn scaled_text(d: &Drawing, t: &Text, factor: f64, base: Option<(HAlign, VAlign)>) -> Text {
    let mut n = t.clone();
    n.height = t.height * factor;
    match t.halign {
        HAlign::Aligned => {
            if let Some(end) = t.align_pt {
                let (a, e) = (t.insert, end);
                n.align_pt = Some(forja_geom::Vec3::new(a.x + (e.x - a.x) * factor, a.y + (e.y - a.y) * factor, e.z));
            }
        }
        HAlign::Fit => {}
        _ => {
            let Some((bh, bv)) = base else { return n };
            let (ah, av) = (forja_render::text_align(bh, bv).0, bv);
            let before = anchor(&frame(d, t), ah, av);
            let after = anchor(&frame(d, &n), ah, av);
            let delta = before - after;
            n.insert = forja_geom::Vec3::new(n.insert.x + delta.x, n.insert.y + delta.y, n.insert.z);
            if let Some(a) = n.align_pt {
                n.align_pt = Some(forja_geom::Vec3::new(a.x + delta.x, a.y + delta.y, a.z));
            }
        }
    }
    n
}

/// MTEXT with every height multiplied by `factor`: its text height, its width (so it wraps
/// where it did), its columns and the absolute `\H` codes inside (`\H2x;` is relative and stays).
fn scaled_mtext(m: &MText, factor: f64) -> MText {
    let mut n = m.clone();
    n.height *= factor;
    n.width *= factor;
    if let Some(c) = &mut n.columns {
        c.scale(factor);
    }
    n.contents = scale_height_codes(&m.contents, factor);
    n
}

fn scale_height_codes(contents: &str, factor: f64) -> String {
    let mut out = String::with_capacity(contents.len());
    let mut chars = contents.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(c);
        let Some(code) = chars.next() else { break };
        out.push(code);
        if code != 'H' {
            continue;
        }
        let mut num = String::new();
        while let Some(d) = chars.peek().copied().filter(|d| d.is_ascii_digit() || matches!(d, '.' | '+' | '-' | 'e' | 'E')) {
            num.push(d);
            chars.next();
        }
        match (chars.peek().copied(), num.parse::<f64>()) {
            (Some(';'), Ok(v)) if v.is_finite() => out.push_str(&(v * factor).to_string()),
            _ => out.push_str(&num),
        }
    }
    out
}

// ---------------- the commands ----------------

/// What a command did to the objects it was given.
#[derive(Default)]
struct Done {
    changed: Vec<Handle>,
    locked: usize,
    other: usize,
}

fn locked_note(n: usize) -> Option<String> {
    (n > 0).then(|| format!("{n} object(s) on a locked layer."))
}

fn report(r: &Done) -> Value {
    let mut v = json!({ "handles": r.changed.iter().map(|h| h.hex()).collect::<Vec<_>>() });
    if let Some(m) = locked_note(r.locked) {
        v["message"] = json!(m);
    }
    v
}

fn nothing_done(r: &Done, what: &str) -> EngineError {
    EngineError::Other(locked_note(r.locked).unwrap_or_else(|| format!("No {what} objects selected.")))
}

/// How the new height of each text is decided.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Factor(f64),
    Height(f64),
}

fn scale_texts(s: &mut Session, hs: &[Handle], size: Size, base: Option<(HAlign, VAlign)>) -> Result<Done> {
    let mut r = Done::default();
    let mut seen = std::collections::HashSet::new();
    // Compute every change first: a refused size leaves the drawing as it was.
    let mut edits: Vec<(Handle, EntityKind)> = Vec::new();
    let d = s.doc()?;
    for h in hs {
        let Some(e) = d.entity(*h) else { continue };
        if !seen.insert(*h) {
            continue;
        }
        let height = match &e.kind {
            EntityKind::Text(t) => frame(d, t).p.height,
            EntityKind::MText(m) => m.height,
            _ => {
                r.other += 1;
                continue;
            }
        };
        if is_locked(s, *h) {
            r.locked += 1;
            continue;
        }
        let factor = match size {
            Size::Factor(f) => f,
            Size::Height(new) => new / height,
        };
        if !(factor.is_finite() && factor > 0.0 && (1.0 / MAX_FACTOR..=MAX_FACTOR).contains(&factor) && height * factor <= MAX_HEIGHT) {
            return Err(bad("scaletext", format!("scaling a text of height {height} by {factor} is out of range")));
        }
        let kind = match &e.kind {
            EntityKind::Text(t) => EntityKind::Text(scaled_text(d, t, factor, base)),
            EntityKind::MText(m) => EntityKind::MText(scaled_mtext(m, factor)),
            _ => continue,
        };
        edits.push((*h, kind));
    }
    let d = s.doc_mut()?;
    for (h, kind) in edits {
        d.modify_entity(h, |e| e.kind = kind)?;
        r.changed.push(h);
    }
    Ok(r)
}

fn justify_texts(s: &mut Session, hs: &[Handle], j: (HAlign, VAlign)) -> Result<Done> {
    let mut r = Done::default();
    let mut seen = std::collections::HashSet::new();
    let mut edits: Vec<(Handle, Text)> = Vec::new();
    let d = s.doc()?;
    for h in hs {
        let Some(e) = d.entity(*h) else { continue };
        if !seen.insert(*h) {
            continue;
        }
        let EntityKind::Text(t) = &e.kind else {
            r.other += 1;
            continue;
        };
        if is_locked(s, *h) {
            r.locked += 1;
            continue;
        }
        edits.push((*h, justified(d, t, j)));
    }
    let d = s.doc_mut()?;
    for (h, t) in edits {
        d.modify_entity(h, |e| e.kind = EntityKind::Text(t))?;
        r.changed.push(h);
    }
    Ok(r)
}

/// A justification code or keyword (`L`, `Left`, `TL`, `A`, `Fit`…).
fn justification(j: &str) -> Option<(HAlign, VAlign)> {
    super::draw::justify(j)
}

/// The base point of SCALETEXT: `None` for Existing.
fn base_point(j: &str) -> Option<Option<(HAlign, VAlign)>> {
    if j.eq_ignore_ascii_case("existing") || j.eq_ignore_ascii_case("e") {
        return Some(None);
    }
    justification(j).filter(|(h, _)| !matches!(h, HAlign::Aligned | HAlign::Fit)).map(Some)
}

/// The height of a TEXT or MTEXT, as the renderer draws it.
fn height_of(s: &Session, h: Handle) -> Option<f64> {
    let d = s.doc().ok()?;
    match &d.entity(h)?.kind {
        EntityKind::Text(t) => Some(frame(d, t).p.height),
        EntityKind::MText(m) => Some(m.height),
        _ => None,
    }
}

fn run_scaletext(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let base = match p.get("base") {
        None | Some(Value::Null) => None,
        Some(v) => v
            .as_str()
            .and_then(base_point)
            .ok_or_else(|| bad("scaletext", "`base` must be existing, L, C, M, R, TL, TC, TR, ML, MC, MR, BL, BC or BR"))?,
    };
    let factor = size_param("scaletext", p, "factor", false)?;
    let height = size_param("scaletext", p, "height", false)?;
    let matched = match p.get("match") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let m = handle_value(v).and_then(|h| height_of(s, h));
            Some(m.filter(|h| h.is_finite() && *h > 0.0).ok_or_else(|| bad("scaletext", "`match` must be the handle of a TEXT or MTEXT"))?)
        }
    };
    let size = match (factor, height, matched) {
        (Some(f), None, None) => Size::Factor(f),
        (None, Some(h), None) | (None, None, Some(h)) => Size::Height(h),
        _ => return Err(bad("scaletext", "give exactly one of `factor`, `height` or `match`")),
    };
    let r = scale_texts(s, &hs, size, base)?;
    if r.changed.is_empty() {
        return Err(nothing_done(&r, "text"));
    }
    s.set_selection(Vec::new());
    Ok(report(&r))
}

fn run_justifytext(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let j = str_param(p, "justify")
        .and_then(justification)
        .ok_or_else(|| bad("justifytext", "`justify` must be L, A, F, C, M, R, TL, TC, TR, ML, MC, MR, BL, BC or BR"))?;
    let r = justify_texts(s, &hs, j)?;
    if r.changed.is_empty() {
        return Err(nothing_done(&r, "TEXT"));
    }
    s.set_selection(Vec::new());
    Ok(report(&r))
}

// ---------------- TXTEXP ----------------

/// The most objects one text may explode into; a text that would make more stays as it is.
const MAX_PIECES: usize = 100_000;

fn mtext_color(c: Option<forja_fonts::MTextColor>) -> Option<forja_color::Color> {
    match c? {
        forja_fonts::MTextColor::Aci(i) => u8::try_from(i).ok().filter(|i| *i > 0).map(forja_color::Color::Index),
        forja_fonts::MTextColor::Rgb(v) => Some(forja_color::Color::True(forja_color::Rgb::from_u32(v))),
    }
}

/// The objects `sh` is drawn with, as copies of `src` (its layer, linetype, … stay).
fn geometry(src: &Entity, z: f64, color: Option<forja_color::Color>, sh: &forja_fonts::Shaped, out: &mut Vec<Entity>) {
    let mut push = |kind: EntityKind| {
        let mut common = src.common.clone();
        if let Some(c) = color {
            common.color = c;
        }
        out.push(Entity { handle: Handle(0), common, kind });
    };
    for st in sh.strokes.iter().filter(|st| st.len() >= 2) {
        match st.as_slice() {
            [a, b] => push(EntityKind::Line(forja_doc::Line { a: a.to3(z), b: b.to3(z) })),
            pts => push(poly(pts, false, z)),
        }
    }
    for outline in sh.glyphs.iter().flatten() {
        // A closed outline may repeat its first point at the end.
        let pts = match outline.as_slice() {
            [first, rest @ .., last] if !rest.is_empty() && first == last => &outline[..outline.len() - 1],
            all => all,
        };
        if pts.len() >= 3 {
            push(poly(pts, true, z));
        }
    }
}

fn poly(pts: &[Vec2], closed: bool, z: f64) -> EntityKind {
    EntityKind::LwPolyline(LwPolyline {
        vertices: pts.iter().map(|p| forja_geom::PolyVertex::new(*p)).collect(),
        closed,
        const_width: 0.0,
        elevation: z,
        plinegen: false,
    })
}

/// What a TEXT or MTEXT explodes into, or `None` to leave it (not a text, nothing drawn, or too
/// large; `too_large` counts the last).
fn text_pieces(d: &Drawing, e: &Entity, too_large: &std::cell::Cell<usize>) -> Option<Vec<Entity>> {
    let mut out = Vec::new();
    let mut count = 0;
    let mut tally = |sh: &forja_fonts::Shaped| {
        count += sh.strokes.iter().filter(|st| st.len() >= 2).count() + sh.glyphs.iter().map(Vec::len).sum::<usize>();
        count <= MAX_PIECES
    };
    match &e.kind {
        EntityKind::Text(t) => {
            let (sh, _) = forja_render::place_text_entity(d, t, &t.value);
            if !tally(&sh) {
                too_large.set(too_large.get() + 1);
                return None;
            }
            geometry(e, t.insert.z, None, &sh, &mut out);
        }
        EntityKind::MText(m) => {
            let layout = forja_render::layout_mtext_entity(d, m);
            if layout.truncated || !layout.pieces.iter().all(|p| tally(&p.shaped)) {
                too_large.set(too_large.get() + 1);
                return None;
            }
            for p in &layout.pieces {
                geometry(e, m.insert.z, mtext_color(p.color), &p.shaped, &mut out);
            }
        }
        _ => return None,
    }
    (!out.is_empty()).then_some(out)
}

/// Explode the texts among `hs`; returns the objects made, and how many texts were on a locked
/// layer or too large.
fn explode_texts(s: &mut Session, hs: &[Handle]) -> Result<(Vec<Handle>, usize, usize)> {
    let locked = {
        let d = s.doc()?;
        hs.iter().filter(|h| d.entity(**h).is_some_and(|e| matches!(e.kind, EntityKind::Text(_) | EntityKind::MText(_))) && is_locked(s, **h)).count()
    };
    let too_large = std::cell::Cell::new(0);
    let made = explode_with(s, hs, |d, e| text_pieces(d, e, &too_large))?;
    Ok((made, locked, too_large.get()))
}

fn run_txtexp(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let (made, locked, too_large) = explode_texts(s, &hs)?;
    if made.is_empty() {
        let why = locked_note(locked)
            .or_else(|| (too_large > 0).then(|| format!("{too_large} text(s) are too large to explode.")))
            .unwrap_or_else(|| "No text objects selected.".into());
        return Err(EngineError::Other(why));
    }
    let mut r = json!({ "handles": made.iter().map(|h| h.hex()).collect::<Vec<_>>() });
    if let Some(m) = locked_note(locked) {
        r["message"] = json!(m);
    }
    Ok(r)
}

#[derive(Default)]
struct TxtExpM {
    sel: SelectPhase,
}

impl TxtExpM {
    fn finish(&self, s: &mut Session, hs: &[Handle]) -> Result<Step> {
        let (made, locked, too_large) = explode_texts(s, hs)?;
        if let Some(m) = locked_note(locked) {
            s.echo(m);
        }
        if too_large > 0 {
            s.echo(format!("{too_large} text(s) are too large to explode."));
        }
        if made.is_empty() {
            s.echo("No text objects selected.");
        }
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

impl Interactive for TxtExpM {
    fn name(&self) -> &'static str {
        "TXTEXP"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            let hs = self.sel.picked.clone();
            return self.finish(s, &hs);
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        self.sel.prompt()
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.sel.feed(s, &i)? {
            SelOutcome::More => Ok(Step::Continue),
            SelOutcome::Empty => Ok(Step::Done),
            SelOutcome::Done(hs) => self.finish(s, &hs),
        }
    }
}

// ---------------- command line ----------------

#[derive(Clone, Copy, PartialEq)]
enum ScaleAsk {
    Select,
    Base,
    Size,
    Match,
    Factor,
}

struct ScaleM {
    ask: ScaleAsk,
    sel: SelectPhase,
    picked: Vec<Handle>,
    base: Option<(HAlign, VAlign)>,
}

impl ScaleM {
    fn new(_s: &Session) -> Self {
        ScaleM { ask: ScaleAsk::Select, sel: SelectPhase::default(), picked: Vec::new(), base: None }
    }

    fn selected(&mut self, hs: Vec<Handle>) -> Step {
        self.picked = hs;
        self.ask = ScaleAsk::Base;
        Step::Continue
    }

    fn apply(&self, s: &mut Session, size: Size) -> Result<Step> {
        let r = match scale_texts(s, &self.picked, size, self.base) {
            Ok(r) => r,
            Err(e) => {
                s.echo(e.to_string());
                return Ok(Step::Continue);
            }
        };
        if let Some(m) = locked_note(r.locked) {
            s.echo(m);
        }
        if r.changed.is_empty() {
            s.echo("No text objects selected.");
        }
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

impl Interactive for ScaleM {
    fn name(&self) -> &'static str {
        "SCALETEXT"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            let hs = self.sel.picked.clone();
            return Ok(self.selected(hs));
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, s: &Session) -> Prompt {
        match self.ask {
            ScaleAsk::Select => self.sel.prompt(),
            ScaleAsk::Base => Prompt::new("Enter a base point option for scaling", KW).kw(&BASES).default("Existing"),
            ScaleAsk::Size => {
                let current = self.picked.iter().find_map(|h| height_of(s, *h));
                let p = Prompt::new("Specify new height", Accept::NUMBER).kw(&["Match object", "Scale factor"]);
                match current {
                    Some(h) => p.default(format!("{h}")),
                    None => p,
                }
            }
            ScaleAsk::Match => Prompt::new("Select a text object with the desired height", Accept::SELECT),
            ScaleAsk::Factor => Prompt::new("Specify scale factor", Accept::NUMBER).default("1"),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.ask {
            ScaleAsk::Select => match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => Ok(self.selected(hs)),
            },
            ScaleAsk::Base => {
                let word = match &i {
                    Input::Keyword(k) => k.as_str(),
                    Input::Enter => "Existing",
                    _ => return Ok(Step::Continue),
                };
                if let Some(b) = base_point(word) {
                    self.base = b;
                    self.ask = ScaleAsk::Size;
                }
                Ok(Step::Continue)
            }
            ScaleAsk::Size => match &i {
                Input::Keyword(k) if k == "Match object" => {
                    self.ask = ScaleAsk::Match;
                    Ok(Step::Continue)
                }
                Input::Keyword(k) if k == "Scale factor" => {
                    self.ask = ScaleAsk::Factor;
                    Ok(Step::Continue)
                }
                Input::Text(t) => match number(t).filter(|v| *v > 0.0) {
                    Some(h) => self.apply(s, Size::Height(h)),
                    None => {
                        s.echo("Requires a positive numeric value.");
                        Ok(Step::Continue)
                    }
                },
                Input::Enter => {
                    // The default: the height stays what it is.
                    s.set_selection(Vec::new());
                    Ok(Step::Done)
                }
                _ => Ok(Step::Continue),
            },
            ScaleAsk::Match => match &i {
                Input::Pick(hs) => match hs.iter().find_map(|h| height_of(s, *h)) {
                    Some(h) => self.apply(s, Size::Height(h)),
                    None => {
                        s.echo("Select a text object.");
                        Ok(Step::Continue)
                    }
                },
                _ => Ok(Step::Continue),
            },
            ScaleAsk::Factor => match &i {
                Input::Text(t) => match number(t).filter(|v| *v > 0.0) {
                    Some(f) => self.apply(s, Size::Factor(f)),
                    None => {
                        s.echo("Requires a positive numeric value.");
                        Ok(Step::Continue)
                    }
                },
                Input::Enter => {
                    s.set_selection(Vec::new());
                    Ok(Step::Done)
                }
                _ => Ok(Step::Continue),
            },
        }
    }
}

struct JustifyM {
    sel: SelectPhase,
    picked: Option<Vec<Handle>>,
}

impl JustifyM {
    fn new(_s: &Session) -> Self {
        JustifyM { sel: SelectPhase::default(), picked: None }
    }
}

impl Interactive for JustifyM {
    fn name(&self) -> &'static str {
        "JUSTIFYTEXT"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            self.picked = Some(self.sel.picked.clone());
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.picked.is_none() {
            return self.sel.prompt();
        }
        Prompt::new("Enter a justification option", KW).kw(&JUSTIFY).default("Left")
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let Some(hs) = self.picked.clone() else {
            return match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => {
                    self.picked = Some(hs);
                    Ok(Step::Continue)
                }
            };
        };
        let word = match &i {
            Input::Keyword(k) => k.as_str(),
            Input::Enter => "Left",
            _ => return Ok(Step::Continue),
        };
        let Some(j) = justification(word) else { return Ok(Step::Continue) };
        let r = justify_texts(s, &hs, j)?;
        if let Some(m) = locked_note(r.locked) {
            s.echo(m);
        }
        if r.changed.is_empty() {
            s.echo("No text objects selected.");
        }
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

#[cfg(test)]
mod tests;
