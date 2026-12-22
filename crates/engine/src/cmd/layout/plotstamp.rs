//! PLOTSTAMP / -PLOTSTAMP: the line of text plots put in a corner of each sheet
//! ([`forja_doc::PlotStamp`]). The settings belong to the session (the app keeps them between
//! runs), not to the drawing.
//!
//! Not here: the log file, `.pss` parameter files and pixel units.

use std::collections::VecDeque;

use forja_doc::{MAX_STAMP_FIELD, MAX_STAMP_OFFSET_MM, PlotStamp, STAMP_HEIGHT_MM, StampCorner, StampFacts, StampJob};
use serde_json::{Value, json};

use super::super::{CommandSpec, always, bad};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

const MM_PER_INCH: f64 = 25.4;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("plotstamp", "Plot Stamp...", run)
            .menu(&["File", "Plot Stamp..."])
            .alias(&["ddplotstamp"])
            .params(
                "{on?, drawingName?, layoutName?, dateTime?, loginName?, deviceName?, paperSize?, plotScale?, singleLine?, vertical?, upsideDown?, fromPaperBorder?: bool, user1?, user2?, font?: text, location?: topLeft|bottomLeft|bottomRight|topRight, offset?: [x,y], height?, units?: mm (default)|inches (of offset and height), reset?: bool} (no parameters: the settings; typed: the Plot Stamp dialog; PLOT `stamp` overrides `on` for one plot)",
            )
            .enabled(always)
            .noundo(),
        CommandSpec::new("-plotstamp", "Plot Stamp", run)
            .params("as PLOTSTAMP (typed: option prompts)")
            .enabled(always)
            .noundo()
            .interactive(|s| Ok(Box::new(StampM::new(s)))),
    ]
}

fn reply(s: &Session) -> Value {
    json!(s.settings.plot_stamp)
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let start = if p.get("reset").and_then(Value::as_bool) == Some(true) { PlotStamp::default() } else { s.settings.plot_stamp.clone() };
    s.settings.plot_stamp = edited(start, p)?;
    Ok(reply(s))
}

/// `stamp` with the parameters in `p`; a bad one is refused and changes nothing.
fn edited(stamp: PlotStamp, p: &Value) -> Result<PlotStamp> {
    let cmd = "plotstamp";
    let mm = match p.get("units").map(|u| u.as_str().map(str::to_ascii_lowercase)) {
        None => 1.0,
        Some(Some(u)) if matches!(u.as_str(), "mm" | "millimeters") => 1.0,
        Some(Some(u)) if matches!(u.as_str(), "in" | "inch" | "inches") => MM_PER_INCH,
        _ => return Err(bad(cmd, "`units` must be mm or inches")),
    };
    let mut v = json!(stamp);
    let known = v.as_object_mut().ok_or_else(|| bad(cmd, "the settings can't be read"))?;
    for (key, given) in p.as_object().into_iter().flatten() {
        if matches!(key.as_str(), "units" | "reset") {
            continue;
        }
        let slot = known.get_mut(key).ok_or_else(|| bad(cmd, format!("unknown setting `{key}`")))?;
        *slot = match key.as_str() {
            "location" => {
                let corner = given.as_str().and_then(StampCorner::parse);
                json!(corner.ok_or_else(|| bad(cmd, "`location` must be topLeft, bottomLeft, bottomRight or topRight"))?)
            }
            "height" => {
                let h = given.as_f64().map(|h| h * mm).filter(|h| (STAMP_HEIGHT_MM.0..=STAMP_HEIGHT_MM.1).contains(h));
                json!(h.ok_or_else(|| bad(cmd, format!("`height` must be {} to {} mm", STAMP_HEIGHT_MM.0, STAMP_HEIGHT_MM.1)))?)
            }
            "offset" => {
                let xy: Vec<f64> = given.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|x| x * mm).collect();
                match xy[..] {
                    [x, y] if x.abs() <= MAX_STAMP_OFFSET_MM && y.abs() <= MAX_STAMP_OFFSET_MM => json!([x, y]),
                    _ => return Err(bad(cmd, format!("`offset` must be [x, y], each within ±{MAX_STAMP_OFFSET_MM} mm"))),
                }
            }
            _ if slot.is_boolean() && !given.is_boolean() => return Err(bad(cmd, format!("`{key}` must be true or false"))),
            _ if slot.is_string() && !given.as_str().is_some_and(|t| t.chars().count() <= MAX_STAMP_FIELD) => {
                return Err(bad(cmd, format!("`{key}` must be text of at most {MAX_STAMP_FIELD} characters")));
            }
            _ => given.clone(),
        };
    }
    let new: PlotStamp = serde_json::from_value(v).map_err(|e| bad(cmd, e.to_string()))?;
    Ok(new.sane())
}

/// The stamp for a plot with parameters `p`: `stamp` (true or false) if it is given, else the
/// settings' `on`. `deviceName` and `paperName` are what
/// [`super::super::plotters::plot_options`] resolved.
pub(crate) fn job(s: &Session, p: &Value, cmd: &str) -> Result<Option<StampJob>> {
    let on = match p.get("stamp") {
        None => s.settings.plot_stamp.on,
        Some(v) => v.as_bool().ok_or_else(|| bad(cmd, "`stamp` must be true or false"))?,
    };
    if !on {
        return Ok(None);
    }
    let text = |key: &str| p.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let st = s.state()?;
    let drawing = st.path.as_deref().and_then(|path| std::path::Path::new(path).file_name()).map(|n| n.to_string_lossy().to_string());
    let facts = StampFacts {
        drawing: drawing.unwrap_or_else(|| st.title.clone()),
        date_time: now(),
        login: login(),
        device: text("deviceName"),
        paper: text("paperName"),
        ..StampFacts::default()
    };
    Ok(Some(StampJob { stamp: s.settings.plot_stamp.clone(), facts }))
}

/// The date and time on this computer.
fn now() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
    }
    // The browser build has no local clock here.
    #[cfg(target_arch = "wasm32")]
    {
        String::new()
    }
}

fn login() -> String {
    ["USER", "USERNAME", "LOGNAME"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default()
}

// ---------- -PLOTSTAMP prompts ----------

const OPTIONS: &[&str] = &["?", "ON", "OFf", "Fields", "User", "LOcation", "Text", "UNits", "eXit"];
const YES_NO: &[&str] = &["Yes", "No"];
const CORNERS: &[&str] = &["TL", "BL", "BR", "TR"];

/// One question of -PLOTSTAMP.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// A yes or no setting.
    Flag(Flag),
    /// User field 1 (false) or 2 (true).
    User(bool),
    Corner,
    Orientation,
    Offset,
    From,
    Font,
    Height,
    Units,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Flag {
    Drawing,
    Layout,
    Date,
    Login,
    Device,
    Paper,
    Scale,
    UpsideDown,
    SingleLine,
}

impl Flag {
    const FIELDS: [Flag; 7] = [Flag::Drawing, Flag::Layout, Flag::Date, Flag::Login, Flag::Device, Flag::Paper, Flag::Scale];

    fn question(self) -> &'static str {
        match self {
            Flag::Drawing => "Include drawing name?",
            Flag::Layout => "Include layout name?",
            Flag::Date => "Include date and time?",
            Flag::Login => "Include login name?",
            Flag::Device => "Include plot device name?",
            Flag::Paper => "Include paper size?",
            Flag::Scale => "Include plot scale?",
            Flag::UpsideDown => "Plot the stamp upside down?",
            Flag::SingleLine => "Single line plot stamp?",
        }
    }
    fn slot(self, st: &mut PlotStamp) -> &mut bool {
        match self {
            Flag::Drawing => &mut st.drawing_name,
            Flag::Layout => &mut st.layout_name,
            Flag::Date => &mut st.date_time,
            Flag::Login => &mut st.login_name,
            Flag::Device => &mut st.device_name,
            Flag::Paper => &mut st.paper_size,
            Flag::Scale => &mut st.plot_scale,
            Flag::UpsideDown => &mut st.upside_down,
            Flag::SingleLine => &mut st.single_line,
        }
    }
}

/// -PLOTSTAMP: an option at a time until Enter. The answers of an option take effect together
/// when its last question is answered; Esc drops them.
struct StampM {
    draft: PlotStamp,
    asks: VecDeque<Ask>,
    /// Offsets and heights are typed and shown in inches.
    inches: bool,
}

impl StampM {
    fn new(s: &Session) -> StampM {
        StampM { draft: s.settings.plot_stamp.clone(), asks: VecDeque::new(), inches: false }
    }
    fn unit(&self) -> f64 {
        if self.inches { MM_PER_INCH } else { 1.0 }
    }
    fn unit_name(&self) -> &'static str {
        if self.inches { "inches" } else { "mm" }
    }
    /// A length in the prompts' units.
    fn shown(&self, mm: f64) -> String {
        let t = format!("{:.4}", mm / self.unit());
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    }
    fn report(&self, s: &mut Session) {
        let st = &self.draft;
        let mut flag = st.clone();
        let chosen: Vec<&str> = [
            (Flag::Drawing, "drawing name"),
            (Flag::Layout, "layout name"),
            (Flag::Date, "date and time"),
            (Flag::Login, "login name"),
            (Flag::Device, "device name"),
            (Flag::Paper, "paper size"),
            (Flag::Scale, "plot scale"),
        ]
        .iter()
        .filter(|(f, _)| *f.slot(&mut flag))
        .map(|(_, n)| *n)
        .collect();
        s.echo(format!(
            "Plot stamp is {}: {}; {} corner, offset {},{} {u}, {} {} {u} high.",
            if st.on { "on" } else { "off" },
            if chosen.is_empty() { "no fields".into() } else { chosen.join(", ") },
            st.location.as_str(),
            self.shown(st.offset[0]),
            self.shown(st.offset[1]),
            st.font,
            self.shown(st.height),
            u = self.unit_name(),
        ));
    }
    fn option(&mut self, s: &mut Session, k: &str) -> Step {
        match k {
            "ON" | "OFf" => {
                self.draft.on = k == "ON";
                self.commit(s);
            }
            "Fields" => self.asks = Flag::FIELDS.into_iter().map(Ask::Flag).collect(),
            "User" => self.asks = [Ask::User(false), Ask::User(true)].into(),
            "LOcation" => self.asks = [Ask::Corner, Ask::Orientation, Ask::Flag(Flag::UpsideDown), Ask::Offset, Ask::From].into(),
            "Text" => self.asks = [Ask::Font, Ask::Height, Ask::Flag(Flag::SingleLine)].into(),
            "UNits" => self.asks = [Ask::Units].into(),
            "?" => self.report(s),
            _ => return Step::Done,
        }
        Step::Continue
    }
    fn commit(&self, s: &mut Session) {
        s.settings.plot_stamp = self.draft.clone();
    }
    fn lengths<const N: usize>(&self, t: &str) -> Option<[f64; N]> {
        let v: Vec<f64> = t.split(',').map(|x| crate::units::parse_distance(x.trim()).map(|x| x * self.unit())).collect::<Option<_>>()?;
        v.try_into().ok()
    }
    /// Take an answer (`None`: Enter, which keeps the value).
    fn answer(&mut self, ask: Ask, t: &str) -> Result<()> {
        let set = |st: &PlotStamp, key: &str, v: Value| {
            edited(st.clone(), &json!({ key: v })).map_err(|e| match e {
                EngineError::BadParams { msg, .. } => EngineError::Other(msg.replace('`', "")),
                other => other,
            })
        };
        let not = |m: &str| EngineError::Other(m.to_string());
        match ask {
            Ask::Flag(f) => *f.slot(&mut self.draft) = t == "Yes",
            // A single full stop empties the field.
            Ask::User(second) => self.draft = set(&self.draft, if second { "user2" } else { "user1" }, json!(if t == "." { "" } else { t }))?,
            Ask::Corner => self.draft = set(&self.draft, "location", json!(t))?,
            Ask::Orientation => self.draft.vertical = t == "Vertical",
            Ask::From => self.draft.from_paper_border = t == "Border",
            Ask::Font => self.draft = set(&self.draft, "font", json!(t))?,
            Ask::Offset => {
                let xy: [f64; 2] = self.lengths(t).ok_or_else(|| not("Enter the offset as x,y."))?;
                self.draft = set(&self.draft, "offset", json!(xy))?;
            }
            Ask::Height => {
                let [h]: [f64; 1] = self.lengths(t).ok_or_else(|| not("Requires a height."))?;
                self.draft = set(&self.draft, "height", json!(h))?;
            }
            Ask::Units => self.inches = t == "Inches",
        }
        Ok(())
    }
}

const KW: Accept = Accept { point: false, number: false, text: false, select: false, enter: true };

fn pick(on: bool, yes: &'static str, no: &'static str) -> &'static str {
    if on { yes } else { no }
}

impl Interactive for StampM {
    fn name(&self) -> &'static str {
        "-PLOTSTAMP"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let st = &self.draft;
        match self.asks.front() {
            None => Prompt::new("Enter a plot stamp option", KW).kw(OPTIONS).default("eXit"),
            Some(Ask::Flag(f)) => Prompt::new(f.question(), KW).kw(YES_NO).default(pick(*f.slot(&mut st.clone()), "Yes", "No")),
            Some(Ask::User(second)) => {
                let (n, now) = if *second { (2, &st.user2) } else { (1, &st.user1) };
                Prompt::new(format!("Enter user defined field {n} (. for none)"), Accept::TEXT).default(now.as_str())
            }
            Some(Ask::Corner) => {
                let now = match st.location {
                    StampCorner::TopLeft => "TL",
                    StampCorner::BottomLeft => "BL",
                    StampCorner::BottomRight => "BR",
                    StampCorner::TopRight => "TR",
                };
                Prompt::new("Enter the plot stamp location", KW).kw(CORNERS).default(now)
            }
            Some(Ask::Orientation) => {
                Prompt::new("Enter the orientation", KW).kw(&["Horizontal", "Vertical"]).default(pick(st.vertical, "Vertical", "Horizontal"))
            }
            Some(Ask::Offset) => {
                let now = format!("{},{}", self.shown(st.offset[0]), self.shown(st.offset[1]));
                Prompt::new(format!("Enter the plot stamp offset x,y in {}", self.unit_name()), Accept::TEXT).default(now)
            }
            Some(Ask::From) => Prompt::new("Offset relative to the printable area or the paper border?", KW)
                .kw(&["Printable", "Border"])
                .default(pick(st.from_paper_border, "Border", "Printable")),
            Some(Ask::Font) => Prompt::new("Enter the font name", Accept::TEXT).default(st.font.as_str()),
            Some(Ask::Height) => Prompt::new(format!("Enter the text height in {}", self.unit_name()), Accept::TEXT).default(self.shown(st.height)),
            Some(Ask::Units) => {
                Prompt::new("Enter the plot stamp units", KW).kw(&["Inches", "Millimeters"]).default(pick(self.inches, "Inches", "Millimeters"))
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let t = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Keyword(t) | Input::Text(t) => Some(t.trim().to_string()).filter(|t| !t.is_empty()),
            Input::Enter => None,
            _ => return Err(EngineError::Other("Invalid option keyword.".into())),
        };
        let Some(ask) = self.asks.front().copied() else {
            return Ok(self.option(s, t.as_deref().unwrap_or("eXit")));
        };
        if let Some(t) = t {
            self.answer(ask, &t)?;
        }
        self.asks.pop_front();
        if self.asks.is_empty() {
            self.commit(s);
        }
        Ok(Step::Continue)
    }
}
