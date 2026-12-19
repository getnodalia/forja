//! FIELD and UPDATEFIELD: text that shows a value the drawing can recompute, such as the date,
//! the drawing's file name, a system variable or a property of another object.
//!
//! A field is kept the way a drawing file can carry it: the text holds the value as last
//! computed (so every viewer and every DXF or DWG reader shows it) and the field's definition
//! sits in the text's extended data (application `FORJA_FIELD`, JSON). UPDATEFIELD computes the
//! definitions again and rewrites the texts that changed. One field fills a whole TEXT or MTEXT,
//! with an optional prefix and suffix around it.
//!
//! Kinds: `date` (`format` such as `yyyy-MM-dd HH:mm`; UTC unless `utcOffset` minutes is given),
//! `drawing` (`property`: filename, filenamenoext, folder), `layout` (the name of the layout the
//! text is in), `variable` (`name`: a system variable) and `object` (`handle` and `property`: layer,
//! color, linetype, handle, type, length, area, radius, diameter, circumference, text, block, x, y,
//! z, rotation). A field on an object that is gone shows `####`, as in AutoCAD.

use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use forja_doc::{Entity, EntityKind, Handle, RawTag, Space};
use forja_geom::Polyline;
use serde_json::{Map, Value, json};

use super::curves::{KW, handle_param, handle_value};
use super::{CommandSpec, bad, find_command, str_param, targets};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

const APP: &str = "FORJA_FIELD";
const CHUNK: usize = 250;
/// What a field shows when the object it reads is gone.
const MISSING: &str = "####";
const KINDS: [&str; 5] = ["Date", "Drawing", "Layout", "Variable", "Object"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("field", "Field...", run_field)
            .menu(&["Insert", "Field..."])
            .params(
                "{kind: date|drawing|layout|variable|object, at (new text) | textHandle (an existing TEXT or MTEXT whose content becomes the field), height?, mtext?: bool, prefix?, suffix?, \
                 date: format? (yyyy-MM-dd), utcOffset? (minutes), time? (unix seconds, fixed instead of now); drawing: property (filename|filenamenoext|folder); \
                 variable: name; object: handle (the object to read), property, decimals? (LUPREC)} → {handle, value}",
            )
            .interactive(|_| Ok(Box::new(FieldM::default()))),
        CommandSpec::new("updatefield", "Update Field", run_update)
            .menu(&["Tools", "Update Fields"])
            .params("{handles? (default every field in the drawing)} → {fields, updated}")
            .interactive(|_| Ok(Box::new(UpdateM))),
    ]
}

// ---------------- storage ----------------

fn encode(def: &Value) -> Vec<RawTag> {
    let chars: Vec<char> = def.to_string().chars().collect();
    let mut tags = vec![RawTag { code: 1001, value: APP.into() }];
    tags.extend(chars.chunks(CHUNK).map(|c| RawTag { code: 1000, value: c.iter().collect() }));
    tags
}

fn decode(xdata: &[RawTag]) -> Option<Value> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let end = xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(xdata.len(), |k| start + 1 + k);
    let text: String = xdata.get(start + 1..end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    serde_json::from_str(&text).ok()
}

/// The xdata without this application's tags.
fn without_field(xdata: &[RawTag]) -> Vec<RawTag> {
    let mut out = Vec::new();
    let mut skipping = false;
    for t in xdata {
        if t.code == 1001 {
            skipping = t.value == APP;
        }
        if !skipping {
            out.push(t.clone());
        }
    }
    out
}

fn is_text(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Text(_) | EntityKind::MText(_))
}

// ---------------- dates ----------------

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// `pattern` with AutoCAD's date picture letters: yyyy yy MMMM MMM MM M dddd ddd dd d HH H hh h mm
/// m ss s tt; text between single quotes is copied.
fn format_date(dt: &DateTime<FixedOffset>, pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().take(200).collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '\'' {
            i += 1;
            while let Some(&q) = chars.get(i) {
                i += 1;
                if q == '\'' {
                    if chars.get(i) == Some(&'\'') {
                        out.push('\'');
                        i += 1;
                        continue;
                    }
                    break;
                }
                out.push(q);
            }
            continue;
        }
        if !"yMdHhmst".contains(c) {
            out.push(c);
            i += 1;
            continue;
        }
        let run = chars.iter().skip(i).take_while(|&&x| x == c).count();
        i += run;
        let month = MONTHS.get(dt.month0() as usize).copied().unwrap_or("");
        let day = DAYS.get(dt.weekday().num_days_from_monday() as usize).copied().unwrap_or("");
        let h12 = if dt.hour().is_multiple_of(12) { 12 } else { dt.hour() % 12 };
        let word = match (c, run) {
            ('y', 1..=2) => format!("{:02}", dt.year().rem_euclid(100)),
            ('y', _) => format!("{:04}", dt.year()),
            ('M', 1) => dt.month().to_string(),
            ('M', 2) => format!("{:02}", dt.month()),
            ('M', 3) => month.chars().take(3).collect(),
            ('M', _) => month.to_string(),
            ('d', 1) => dt.day().to_string(),
            ('d', 2) => format!("{:02}", dt.day()),
            ('d', 3) => day.chars().take(3).collect(),
            ('d', _) => day.to_string(),
            ('H', 1) => dt.hour().to_string(),
            ('H', _) => format!("{:02}", dt.hour()),
            ('h', 1) => h12.to_string(),
            ('h', _) => format!("{h12:02}"),
            ('m', 1) => dt.minute().to_string(),
            ('m', _) => format!("{:02}", dt.minute()),
            ('s', 1) => dt.second().to_string(),
            ('s', _) => format!("{:02}", dt.second()),
            _ => (if dt.hour() < 12 { "AM" } else { "PM" }).to_string(),
        };
        out.push_str(&word);
    }
    out
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn date_text(def: &Value) -> std::result::Result<String, String> {
    let secs = def.get("time").and_then(Value::as_i64).unwrap_or_else(now_secs);
    let minutes = def.get("utcOffset").and_then(Value::as_i64).unwrap_or(0).clamp(-14 * 60, 14 * 60);
    let offset = FixedOffset::east_opt(i32::try_from(minutes * 60).unwrap_or(0)).ok_or("bad UTC offset")?;
    let dt = DateTime::from_timestamp(secs, 0).ok_or("the time is out of range")?.with_timezone(&offset);
    Ok(format_date(&dt, str_param(def, "format").unwrap_or("yyyy-MM-dd")))
}

// ---------------- evaluation ----------------

fn number_text(v: f64, decimals: usize) -> String {
    if v.is_finite() { format!("{v:.decimals$}") } else { MISSING.into() }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Array(a) => a.iter().map(value_text).collect::<Vec<_>>().join(","),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A property of `e`, as text (`None`: this object has no such property).
fn object_property(e: &Entity, prop: &str, decimals: usize) -> Option<String> {
    let n = |v: f64| Some(number_text(v, decimals));
    let k = &e.kind;
    match prop {
        "layer" => return Some(e.common.layer.clone()),
        "color" => return Some(e.common.color.name()),
        "linetype" => return Some(e.common.linetype.clone()),
        "handle" => return Some(e.handle.hex()),
        "type" => return Some(k.type_name().to_string()),
        _ => {}
    }
    match (prop, k) {
        ("length", EntityKind::Line(l)) => n((l.b - l.a).len()),
        ("length", EntityKind::Arc(a)) => n(forja_geom::Arc::new(a.center.xy(), a.radius, a.start, a.end).len()),
        ("length", EntityKind::LwPolyline(p)) => n(Polyline { vertices: p.vertices.clone(), closed: p.closed }.len()),
        ("area", EntityKind::Circle(c)) => n(std::f64::consts::PI * c.radius * c.radius),
        ("area", EntityKind::LwPolyline(p)) => n(Polyline { vertices: p.vertices.clone(), closed: p.closed }.area().abs()),
        ("radius", EntityKind::Circle(c)) => n(c.radius),
        ("radius", EntityKind::Arc(a)) => n(a.radius),
        ("diameter", EntityKind::Circle(c)) => n(2.0 * c.radius),
        ("diameter", EntityKind::Arc(a)) => n(2.0 * a.radius),
        ("circumference", EntityKind::Circle(c)) => n(2.0 * std::f64::consts::PI * c.radius),
        ("text", EntityKind::Text(t)) => Some(t.value.clone()),
        ("text", EntityKind::MText(t)) => Some(t.contents.replace("\\P", "\n")),
        ("block", EntityKind::Insert(i)) => Some(i.block.clone()),
        ("x" | "y" | "z" | "rotation", _) => {
            let (p, rot) = match k {
                EntityKind::Text(t) => (t.insert, t.rotation),
                EntityKind::MText(t) => (t.insert, t.rotation),
                EntityKind::Insert(i) => (i.insert, i.rotation),
                EntityKind::Circle(c) => (c.center, 0.0),
                EntityKind::Arc(a) => (a.center, 0.0),
                EntityKind::Line(l) => (l.a, 0.0),
                EntityKind::Point(pt) => (pt.p, 0.0),
                _ => return None,
            };
            match prop {
                "x" => n(p.x),
                "y" => n(p.y),
                "z" => n(p.z),
                _ => n(rot.to_degrees()),
            }
        }
        _ => None,
    }
}

/// The text a field shows now. `home`: the text's layout name ("Model" in model space).
fn evaluate(s: &Session, def: &Value, home: &str) -> std::result::Result<String, String> {
    let d = s.doc().map_err(|e| e.to_string())?;
    let decimals =
        def.get("decimals").and_then(Value::as_u64).map_or_else(|| d.header.i64("LUPREC", 4).clamp(0, 16) as usize, |v| v.min(16) as usize);
    let shown = match str_param(def, "kind").unwrap_or("") {
        "date" => date_text(def)?,
        "layout" => home.to_string(),
        "drawing" => {
            let path = s.state().ok().and_then(|st| st.path.clone()).unwrap_or_else(|| "Drawing1.dxf".into());
            let p = std::path::Path::new(&path);
            let name = p.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            match str_param(def, "property").unwrap_or("") {
                "filename" => name,
                "filenamenoext" => p.file_stem().map_or(name, |n| n.to_string_lossy().into_owned()),
                "folder" => p.parent().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                other => return Err(format!("unknown drawing property `{other}` (filename, filenamenoext or folder)")),
            }
        }
        "variable" => {
            let name = str_param(def, "name").unwrap_or("");
            crate::sysvars::get(s, name).map(|v| value_text(&v)).ok_or_else(|| format!("unknown system variable `{name}`"))?
        }
        "object" => {
            let prop = str_param(def, "property").unwrap_or("").to_ascii_lowercase();
            let Some(h) = handle_param(def, "handle") else { return Err("`handle` is required".into()) };
            match d.entity(h) {
                None => MISSING.into(),
                Some(e) => object_property(e, &prop, decimals).ok_or_else(|| format!("a {} has no `{prop}` (layer, color, linetype, handle, type, length, area, radius, diameter, circumference, text, block, x, y, z, rotation)", e.kind.type_name()))?,
            }
        }
        other => return Err(format!("unknown field kind `{other}` (date, drawing, layout, variable or object)")),
    };
    Ok(format!("{}{}{}", str_param(def, "prefix").unwrap_or(""), shown, str_param(def, "suffix").unwrap_or("")))
}

/// Text for an MTEXT: the characters its codes would read are escaped.
fn mtext_safe(t: &str) -> String {
    let mut out = String::new();
    for c in t.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\P"),
            c => out.push(c),
        }
    }
    out
}

/// The layout a text belongs to.
fn home_of(s: &Session, h: Handle) -> String {
    match s.doc().ok().and_then(|d| d.space_of(h)) {
        Some(Space::Paper(name)) => name,
        _ => "Model".into(),
    }
}

// ---------------- FIELD ----------------

/// The definition from the JSON parameters: the known keys only, checked by evaluating it once.
fn definition(s: &Session, p: &Value, home: &str) -> Result<Value> {
    let kind = str_param(p, "kind")
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| bad("field", "`kind` is required: date, drawing, layout, variable or object"))?;
    let mut def = Map::new();
    def.insert("kind".into(), json!(kind));
    for key in ["format", "utcOffset", "time", "property", "name", "decimals", "prefix", "suffix"] {
        if let Some(v) = p.get(key) {
            def.insert(key.into(), v.clone());
        }
    }
    if kind == "object" {
        let h = handle_param(p, "handle").ok_or_else(|| bad("field", "an object field needs the object's `handle`"))?;
        s.doc()?.entity(h).ok_or_else(|| bad("field", format!("no object {}", h.hex())))?;
        def.insert("handle".into(), json!(h.hex()));
    }
    let def = Value::Object(def);
    evaluate(s, &def, home).map_err(|m| bad("field", m))?;
    Ok(def)
}

fn run_field(s: &mut Session, p: &Value) -> Result<Value> {
    // `textHandle` is an existing TEXT or MTEXT to turn into the field; otherwise `at` says where
    // a new text goes. (`handle` is the object an object field reads.)
    let target = p.get("textHandle").and_then(handle_value);
    if target.is_none() && p.get("at").is_none() {
        return Err(bad("field", "`at` (where the new text goes) or `textHandle` (an existing text) is required"));
    }
    let home = target.map_or_else(
        || match s.space() {
            Space::Paper(name) => name,
            Space::Model => "Model".into(),
        },
        |h| home_of(s, h),
    );
    let def = definition(s, p, &home)?;
    let value = evaluate(s, &def, &home).map_err(|m| bad("field", m))?;
    let h = match target {
        Some(h) => {
            let e = s.doc()?.entity(h).ok_or_else(|| bad("field", format!("no object {}", h.hex())))?;
            if !is_text(&e.kind) {
                return Err(bad("field", "a field goes in TEXT or MTEXT"));
            }
            if super::curves::is_locked(s, h) {
                return Err(bad("field", "the text is on a locked layer"));
            }
            h
        }
        None => {
            let mut q = p.clone();
            if let Value::Object(m) = &mut q {
                m.remove("handle");
                m.insert("text".into(), json!("-"));
            }
            let id = if p.get("mtext").and_then(Value::as_bool) == Some(true) { "mtext" } else { "text" };
            let spec = find_command(id).ok_or_else(|| EngineError::UnknownCommand(id.into()))?;
            let made = (spec.run)(s, &q)?;
            made.get("handle")
                .or_else(|| made.get("handles").and_then(|a| a.get(0)))
                .and_then(handle_value)
                .ok_or_else(|| bad("field", "the text was not created"))?
        }
    };
    write_field(s, h, &def, &value)?;
    Ok(json!({ "handles": [h.hex()], "handle": h.hex(), "value": value }))
}

/// Put `value` in the text and the definition in its extended data.
fn write_field(s: &mut Session, h: Handle, def: &Value, value: &str) -> Result<()> {
    let tags = encode(def);
    s.doc_mut()?.modify_entity(h, |e| {
        e.common.xdata = without_field(&e.common.xdata).into_iter().chain(tags).collect();
        match &mut e.kind {
            EntityKind::Text(t) => t.value = value.to_string(),
            EntityKind::MText(t) => t.contents = mtext_safe(value),
            _ => {}
        }
    })?;
    Ok(())
}

// ---------------- UPDATEFIELD ----------------

/// Every TEXT and MTEXT with a field, in the drawing's spaces.
fn all_fields(s: &Session) -> Vec<Handle> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let paper = d.layouts.iter().flat_map(|l| l.entities.iter());
    d.model.iter().chain(paper).filter(|e| is_text(&e.kind) && decode(&e.common.xdata).is_some()).map(|e| e.handle).collect()
}

fn run_update(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = if p.get("handles").is_some() || !s.selection().is_empty() { targets(s, p)? } else { all_fields(s) };
    let mut fields = 0usize;
    let mut changes: Vec<(Handle, String)> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    for h in hs.into_iter().take(100_000) {
        let Some(e) = s.doc()?.entity(h) else { continue };
        let Some(def) = decode(&e.common.xdata).filter(|_| is_text(&e.kind)) else { continue };
        fields += 1;
        let home = home_of(s, h);
        match evaluate(s, &def, &home) {
            Ok(v) => {
                let current = match &e.kind {
                    EntityKind::Text(t) => t.value.clone(),
                    EntityKind::MText(t) => t.contents.clone(),
                    _ => continue,
                };
                let wanted = if matches!(e.kind, EntityKind::MText(_)) { mtext_safe(&v) } else { v.clone() };
                if current != wanted {
                    changes.push((h, v));
                }
            }
            Err(m) => failed.push(json!({ "handle": h.hex(), "error": m })),
        }
    }
    let updated = changes.len();
    for (h, v) in changes {
        let def = s.doc()?.entity(h).and_then(|e| decode(&e.common.xdata)).unwrap_or(Value::Null);
        write_field(s, h, &def, &v)?;
    }
    let msg = format!(
        "{fields} field(s) found, {updated} updated{}.",
        if failed.is_empty() { String::new() } else { format!(", {} could not be computed", failed.len()) }
    );
    Ok(json!({ "fields": fields, "updated": updated, "failed": failed, "message": msg }))
}

struct UpdateM;

impl Interactive for UpdateM {
    fn name(&self) -> &'static str {
        "UPDATEFIELD"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        // No pick: every field in the drawing, as when nothing is selected in AutoCAD.
        let r = run_update(s, &json!({ "handles": all_fields(s).iter().map(|h| h.hex()).collect::<Vec<_>>() }))?;
        if let Some(m) = r.get("message").and_then(Value::as_str) {
            s.echo(m);
        }
        Ok(Step::Done)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("", Accept::SELECT)
    }
    fn input(&mut self, _s: &mut Session, _i: Input) -> Result<Step> {
        Ok(Step::Done)
    }
}

// ---------------- typed FIELD ----------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Kind,
    Format,
    Property,
    Name,
    Pick,
    At,
}

struct FieldM {
    stage: Stage,
    def: Map<String, Value>,
}

impl Default for FieldM {
    fn default() -> Self {
        FieldM { stage: Stage::Kind, def: Map::new() }
    }
}

impl FieldM {
    fn set(&mut self, k: &str, v: Value) {
        self.def.insert(k.into(), v);
    }
}

impl Interactive for FieldM {
    fn name(&self) -> &'static str {
        "FIELD"
    }
    fn begin(&mut self, _s: &mut Session) -> Result<Step> {
        Ok(Step::Continue)
    }
    fn prompt(&self, s: &Session) -> Prompt {
        match self.stage {
            Stage::Kind => Prompt::new("Enter field type", KW).kw(&KINDS).default("Date"),
            Stage::Format => Prompt::new("Enter date format", Accept::TEXT).default("yyyy-MM-dd"),
            Stage::Property => {
                Prompt::new("Enter property (filename, filenamenoext, folder; for an object: layer, length, area, radius, text...)", Accept::TEXT)
            }
            Stage::Name => Prompt::new("Enter system variable name", Accept::TEXT),
            Stage::Pick => Prompt::new("Select object", Accept::SELECT),
            Stage::At => {
                let h = s.doc().map_or(0.2, |d| d.header.f64("TEXTSIZE", 0.2));
                Prompt::new(format!("Specify start point of text <height {h}>"), Accept::POINT)
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let retry = |m: &str| EngineError::Other(m.to_string());
        match (self.stage, i) {
            (Stage::Kind, Input::Keyword(k)) => {
                let kind = k.to_ascii_lowercase();
                self.set("kind", json!(kind));
                self.stage = match kind.as_str() {
                    "date" => Stage::Format,
                    "drawing" => Stage::Property,
                    "variable" => Stage::Name,
                    "object" => Stage::Pick,
                    _ => Stage::At,
                };
            }
            (Stage::Kind, Input::Enter) => {
                self.set("kind", json!("date"));
                self.stage = Stage::Format;
            }
            (Stage::Format, Input::Text(t)) if !t.trim().is_empty() => {
                self.set("format", json!(t.trim()));
                self.stage = Stage::At;
            }
            (Stage::Format, Input::Enter) => self.stage = Stage::At,
            (Stage::Property, Input::Text(t)) if !t.trim().is_empty() => {
                self.set("property", json!(t.trim().to_ascii_lowercase()));
                self.stage = Stage::At;
            }
            (Stage::Name, Input::Text(t)) if !t.trim().is_empty() => {
                self.set("name", json!(t.trim()));
                self.stage = Stage::At;
            }
            (Stage::Pick, Input::Pick(hs)) => {
                let h = hs.first().ok_or_else(|| retry("Nothing selected."))?;
                self.set("handle", json!(h.hex()));
                self.stage = Stage::Property;
            }
            (Stage::At, Input::Point(at)) => {
                let mut p = Value::Object(self.def.clone());
                p["at"] = json!([at.x, at.y]);
                // The object the field reads is `handle`; the text is new.
                match run_field(s, &p) {
                    Ok(v) => {
                        if let Some(t) = v.get("value").and_then(Value::as_str) {
                            s.echo(format!("Field: {t}"));
                        }
                        return Ok(Step::Done);
                    }
                    Err(EngineError::BadParams { msg, .. }) => return Err(retry(&msg)),
                    Err(e) => return Err(e),
                }
            }
            _ => return Ok(Step::Continue),
        }
        Ok(Step::Continue)
    }
}
