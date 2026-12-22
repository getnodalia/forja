// SPDX-License-Identifier: MIT OR Apache-2.0
//! -PAGESETUP and -PLOT typed at the command line. The answers are collected as the JSON params
//! of `pagesetup` and `plot`, so validation and the undo step are those of the JSON forms. Enter
//! keeps the current value: nothing is sent for it.

use forja_doc::{PageSetup, Space};
use serde_json::{Map, Value, json};

use super::super::plotters::{self, plot_options};
use super::super::{CommandSpec, bad, has_doc};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step, Vec2};

/// Keyword-only: spaces separate inputs.
const KW: Accept = Accept { point: false, number: false, text: false, select: false, enter: true };

/// The device a plot starts on when the layout names none.
const PDF_DEVICE: &str = "Forja PDF";

const IN_MODEL: &str = "open a layout tab first: model-space page setups are not stored yet";

/// -PAGESETUP sets a layout's page; model space has none to set.
fn in_layout(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    match s.layout_space() {
        Space::Paper(_) => Ok(()),
        Space::Model => Err(IN_MODEL.into()),
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("-pagesetup", "Page Setup Manager...", super::run_pagesetup)
            .params("(as `pagesetup`; typed: the current layout's device, paper, orientation, scale, offset, plot styles and lineweights)")
            .enabled(in_layout)
            .interactive(|s| Ok(Box::new(DashM::page_setup(s)?))),
        CommandSpec::new("-plot", "Plot", |s, p| super::run_plot(s, &plot_options(s, p, "plot")?, "plot"))
            .params("(as `plot`; typed: the questions of a plot, basic or detailed)")
            .noundo()
            .interactive(|s| Ok(Box::new(DashM::plot(s)))),
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Detailed,
    Layout,
    Device,
    Paper,
    Orientation,
    Area,
    FirstCorner,
    SecondCorner(Vec2),
    Scale,
    Offset,
    Styles,
    Table,
    Lineweights,
    File,
    Save,
    Proceed,
}

struct DashM {
    plot: bool,
    ask: Ask,
    detailed: bool,
    /// `None` plots model space.
    layout: Option<String>,
    /// The device the paper questions are about.
    device: String,
    params: Map<String, Value>,
    path: String,
    save: bool,
}

fn refuse(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

/// An engine refusal as a re-prompt message (no `invalid parameters for …` prefix).
fn retry(e: EngineError) -> EngineError {
    match e {
        EngineError::BadParams { msg, .. } => EngineError::Other(msg),
        other => other,
    }
}

fn typed(i: &Input) -> Option<&str> {
    match i {
        Input::Text(t) | Input::Keyword(t) => Some(t.trim()).filter(|t| !t.is_empty()),
        _ => None,
    }
}

fn yes_no(b: bool) -> &'static str {
    if b { "Yes" } else { "No" }
}

/// `Yes`/`No` typed, or `default` for Enter.
fn answer(i: &Input, default: bool) -> Result<bool> {
    match typed(i) {
        None => Ok(default),
        Some("Yes") => Ok(true),
        Some("No") => Ok(false),
        Some(_) => Err(refuse("Requires Yes or No.")),
    }
}

fn scale_text(scale: f64) -> String {
    if scale > 0.0 && scale < 1.0 { format!("1:{}", trim_number(1.0 / scale)) } else { format!("{}:1", trim_number(scale)) }
}

fn trim_number(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl DashM {
    fn page_setup(s: &Session) -> Result<Self> {
        let Space::Paper(name) = s.layout_space() else {
            return Err(bad("-pagesetup", IN_MODEL));
        };
        let device = s.doc()?.layout(&name).map(|l| l.page.device.clone()).unwrap_or_default();
        Ok(Self::new(false, Ask::Device, Some(name), device))
    }

    fn plot(s: &Session) -> Self {
        let layout = match s.layout_space() {
            Space::Paper(n) => Some(n),
            Space::Model => None,
        };
        Self::new(true, Ask::Detailed, layout, String::new())
    }

    fn new(plot: bool, ask: Ask, layout: Option<String>, device: String) -> Self {
        Self { plot, ask, detailed: false, layout, device, params: Map::new(), path: String::new(), save: false }
    }

    fn page(&self, s: &Session) -> Option<PageSetup> {
        let name = self.layout.as_deref()?;
        Some(s.doc().ok()?.layout(name)?.page.clone())
    }

    /// Millimetres per typed paper unit.
    fn unit_mm(&self, s: &Session) -> f64 {
        let Ok(d) = s.doc() else { return 1.0 };
        self.page(s).map_or_else(|| forja_render::paper::paper_unit_mm(d), |p| forja_render::paper::page_unit_mm(d, &p))
    }

    /// The device `-plot` offers: the layout's, when it names a known one.
    fn default_device(&self, s: &Session) -> String {
        let of_layout = self.page(s).and_then(|p| plotters::find_device(&p.device));
        of_layout.map_or_else(|| PDF_DEVICE.to_string(), |d| d.name)
    }

    fn papers(&self) -> Vec<String> {
        match plotters::find_device(&self.device) {
            Some(d) => d.papers.iter().map(|p| p.name.clone()).collect(),
            None => forja_render::PAPER_SIZES.iter().map(|p| p.name.to_string()).collect(),
        }
    }

    fn knows_paper(&self, name: &str) -> bool {
        match plotters::find_device(&self.device) {
            Some(d) => plotters::device_paper(&d, name).is_some(),
            None => forja_render::paper_size(name).is_some(),
        }
    }

    /// The path a plot is offered: `<drawing>-<layout>` beside the drawing, in the device's format.
    fn default_file(&self, s: &Session) -> String {
        let drawing = s.state().ok().and_then(|st| st.path.clone());
        let stem = drawing.as_deref().and_then(|p| std::path::Path::new(p).file_stem()).map(|n| n.to_string_lossy().into_owned());
        let layout = self.layout.as_deref().unwrap_or("Model");
        let extension = plotters::find_device(&self.device).map_or("pdf", |d| d.output.as_str());
        super::saveas::unused_beside(s, &format!("{}-{layout}", stem.as_deref().unwrap_or("Drawing")), extension)
    }

    /// The params of the plot as answered so far.
    fn plot_params(&self) -> Value {
        let mut q = self.params.clone();
        q.insert("layout".into(), json!(self.layout.as_deref().unwrap_or("Model")));
        q.insert("path".into(), json!(self.path));
        q.insert("device".into(), json!(self.device));
        Value::Object(q)
    }

    fn apply_page_setup(&self, s: &mut Session) -> Result<()> {
        let mut q = self.params.clone();
        if let Some(fit) = q.remove("fit") {
            q.insert("scaleToFit".into(), fit);
        }
        // What only a plot takes.
        q.retain(|k, _| !matches!(k.as_str(), "plotArea" | "window"));
        q.insert("layout".into(), json!(self.layout));
        if self.plot {
            q.insert("device".into(), json!(self.device));
        }
        super::run_pagesetup(s, &Value::Object(q)).map_err(retry)?;
        Ok(())
    }

    fn run_the_plot(&self, s: &mut Session) -> Result<()> {
        let q = self.plot_params();
        let options = plot_options(s, &q, "plot").map_err(retry)?;
        super::run_plot(s, &options, "plot").map_err(retry)?;
        s.echo(format!("Plotted to {}", self.path));
        Ok(())
    }

    /// The question after the one just answered; `None` when there is none left.
    fn after(&self, asked: Ask) -> Option<Ask> {
        let model = self.layout.is_none();
        let styled = self.params.get("plotStyleTable").and_then(Value::as_str) != Some("None");
        let last = |save: bool| if save { Ask::Save } else { Ask::Proceed };
        Some(match asked {
            Ask::Detailed => Ask::Layout,
            Ask::Layout => Ask::Device,
            Ask::Device if self.plot && !self.detailed => Ask::File,
            Ask::Device => Ask::Paper,
            Ask::Paper => Ask::Orientation,
            Ask::Orientation if self.plot && model => Ask::Area,
            Ask::Orientation => Ask::Scale,
            Ask::Area if self.params.get("plotArea").and_then(Value::as_str) == Some("window") => Ask::FirstCorner,
            Ask::Area => Ask::Scale,
            Ask::FirstCorner => return None,
            Ask::SecondCorner(_) => Ask::Scale,
            Ask::Scale if self.plot && model => Ask::Offset,
            Ask::Scale if self.plot => Ask::Styles,
            Ask::Scale => Ask::Offset,
            Ask::Offset => Ask::Styles,
            Ask::Styles if styled => Ask::Table,
            Ask::Styles | Ask::Table => Ask::Lineweights,
            Ask::Lineweights if self.plot => Ask::File,
            Ask::Lineweights => return None,
            Ask::File => last(!model),
            Ask::Save => Ask::Proceed,
            Ask::Proceed => return None,
        })
    }

    /// Take the answer to the current question. `Ok(false)` when the question was only listed.
    fn take(&mut self, s: &mut Session, input: &Input) -> Result<bool> {
        match self.ask {
            Ask::Detailed => self.detailed = answer(input, false)?,
            Ask::Layout => match typed(input) {
                Some("?") => {
                    s.echo("Model");
                    for name in s.doc()?.layouts.iter().map(|l| l.name.clone()).collect::<Vec<_>>() {
                        s.echo(name);
                    }
                    return Ok(false);
                }
                Some(n) if n.eq_ignore_ascii_case("model") => self.layout = None,
                Some(n) => self.layout = Some(super::layout_name("-plot", s.doc()?, n).map_err(retry)?),
                None => {}
            },
            Ask::Device => match typed(input) {
                Some("?") => {
                    for name in plotters::device_names() {
                        s.echo(name);
                    }
                    return Ok(false);
                }
                Some(n) if !self.plot && n.eq_ignore_ascii_case(plotters::NO_DEVICE) => {
                    self.device = plotters::NO_DEVICE.into();
                    self.params.insert("device".into(), json!(self.device));
                }
                Some(n) => {
                    let dev = plotters::find_device(n).ok_or_else(|| refuse(format!("Unknown plotter \"{n}\".")))?;
                    self.device = dev.name;
                    if !self.plot {
                        self.params.insert("device".into(), json!(self.device));
                    }
                }
                None if self.plot => self.device = self.default_device(s),
                None => {}
            },
            Ask::Paper => match typed(input) {
                Some("?") => {
                    for name in self.papers() {
                        s.echo(name);
                    }
                    return Ok(false);
                }
                Some(n) if self.knows_paper(n) => {
                    self.params.insert("paper".into(), json!(n));
                }
                Some(n) => return Err(refuse(format!("Unknown paper size \"{n}\"."))),
                None => {}
            },
            Ask::Orientation => match typed(input) {
                Some("Landscape") => {
                    self.params.insert("landscape".into(), json!(true));
                }
                Some("Portrait") => {
                    self.params.insert("landscape".into(), json!(false));
                }
                Some(_) => return Err(refuse("Requires Portrait or Landscape.")),
                None => {}
            },
            Ask::Area => {
                let area = typed(input).unwrap_or("Extents");
                if !["Display", "Extents", "Limits", "Window"].contains(&area) {
                    return Err(refuse("Requires Display, Extents, Limits or Window."));
                }
                self.params.insert("plotArea".into(), json!(area.to_ascii_lowercase()));
            }
            Ask::FirstCorner => {
                let Input::Point(a) = input else { return Err(refuse("Requires a point.")) };
                self.ask = Ask::SecondCorner(*a);
                return Ok(false);
            }
            Ask::SecondCorner(a) => {
                let Input::Point(b) = input else { return Err(refuse("Requires a point.")) };
                if (b.x - a.x).abs() <= 1e-9 || (b.y - a.y).abs() <= 1e-9 {
                    return Err(refuse("The window needs a width and a height."));
                }
                self.params.insert("window".into(), json!([[a.x, a.y], [b.x, b.y]]));
            }
            Ask::Scale => match typed(input) {
                Some("Fit") => {
                    self.params.insert("fit".into(), json!(true));
                }
                Some(t) => {
                    let k = super::parse_scale(&json!(t)).ok_or_else(|| refuse("Requires a positive scale such as 1:50, or Fit."))?;
                    self.params.insert("scale".into(), json!(k));
                    self.params.insert("fit".into(), json!(false));
                }
                None => {}
            },
            Ask::Offset => match typed(input) {
                Some("Center") => {
                    self.params.insert("center".into(), json!(true));
                }
                Some(t) => {
                    let unit = self.unit_mm(s);
                    let mm = |v: &str| v.trim().parse::<f64>().ok().map(|v| v * unit).filter(|v| v.abs() <= forja_render::paper::MAX_PLOT_OFFSET_MM);
                    let (x, y) = t.split_once(',').ok_or_else(|| refuse("Requires x,y or Center."))?;
                    let (Some(x), Some(y)) = (mm(x), mm(y)) else { return Err(refuse("Requires x,y or Center.")) };
                    self.params.insert("center".into(), json!(false));
                    self.params.insert("offset".into(), json!([x, y]));
                }
                None => {}
            },
            Ask::Styles => {
                let now = self.page(s).is_some_and(|p| !forja_doc::no_plot_style_table(&p.plot_style_table));
                if !answer(input, now)? {
                    self.params.insert("plotStyleTable".into(), json!("None"));
                }
            }
            Ask::Table => {
                let d = s.doc()?;
                let names = forja_doc::plot_style_table_names(d);
                match typed(input) {
                    Some("?") => {
                        for name in names {
                            s.echo(name);
                        }
                        return Ok(false);
                    }
                    Some(".") => {
                        self.params.insert("plotStyleTable".into(), json!("None"));
                    }
                    Some(n) => {
                        let found = names
                            .into_iter()
                            .find(|t| t.eq_ignore_ascii_case(n))
                            .ok_or_else(|| refuse(format!("Unknown plot style table \"{n}\".")))?;
                        self.params.insert("plotStyleTable".into(), json!(found));
                    }
                    None => {}
                }
            }
            Ask::Lineweights => {
                let now = self.page(s).is_none_or(|p| p.lineweights);
                let v = answer(input, now)?;
                if matches!(input, Input::Keyword(_) | Input::Text(_)) {
                    self.params.insert("lineweights".into(), json!(v));
                }
            }
            Ask::File => {
                self.path = typed(input).map_or_else(|| self.default_file(s), str::to_string);
                // A path the device cannot write (another format) is asked again here.
                plot_options(s, &self.plot_params(), "plot").map_err(retry)?;
            }
            Ask::Save => self.save = answer(input, false)?,
            Ask::Proceed => {
                if answer(input, true)? {
                    self.run_the_plot(s)?;
                }
                if self.save {
                    self.apply_page_setup(s)?;
                }
            }
        }
        Ok(true)
    }
}

impl Interactive for DashM {
    fn name(&self) -> &'static str {
        if self.plot { "-PLOT" } else { "-PAGESETUP" }
    }

    fn prompt(&self, s: &Session) -> Prompt {
        let page = self.page(s);
        let question = |m: &str, on: bool| Prompt::new(m, KW).kw(&["Yes", "No"]).default(yes_no(on));
        match self.ask {
            Ask::Detailed => question("Detailed plot configuration?", false),
            Ask::Layout => Prompt::new("Enter a layout name", Accept::TEXT).kw(&["?"]).default(self.layout.clone().unwrap_or_else(|| "Model".into())),
            Ask::Device => {
                let now = if self.plot { self.default_device(s) } else { self.device.clone() };
                Prompt::new("Enter an output device name", Accept::TEXT).kw(&["?"]).default(if now.is_empty() {
                    plotters::NO_DEVICE.into()
                } else {
                    now
                })
            }
            Ask::Paper => {
                let now = page.map(|p| p.paper).or_else(|| plotters::find_device(&self.device).map(|d| d.default_paper));
                let p = Prompt::new("Enter paper size", Accept::TEXT).kw(&["?"]);
                match now {
                    Some(n) => p.default(n),
                    None => p,
                }
            }
            Ask::Orientation => {
                let landscape = page.map(|p| p.landscape).unwrap_or(true);
                Prompt::new("Enter drawing orientation", KW).kw(&["Portrait", "Landscape"]).default(if landscape { "Landscape" } else { "Portrait" })
            }
            Ask::Area => Prompt::new("Enter plot area", KW).kw(&["Display", "Extents", "Limits", "Window"]).default("Extents"),
            Ask::FirstCorner => Prompt::new("Specify first corner of the plot window", Accept::POINT),
            Ask::SecondCorner(a) => {
                let mut p = Prompt::new("Specify opposite corner", Accept::POINT);
                p.base = Some(a);
                p.corner = true;
                p
            }
            Ask::Scale => {
                let unit = if self.unit_mm(s) > 1.0 { "Inches" } else { "Millimeters" };
                let now = match &page {
                    Some(p) if p.scale_to_fit => "Fit".to_string(),
                    Some(p) => scale_text(p.scale),
                    None => "Fit".to_string(),
                };
                Prompt::new(format!("Enter plot scale (Plotted {unit}=Drawing Units)"), Accept::TEXT).kw(&["Fit"]).default(now)
            }
            Ask::Offset => {
                let unit = self.unit_mm(s);
                let now = match &page {
                    Some(p) => format!("{:.2},{:.2}", p.offset_mm[0] / unit, p.offset_mm[1] / unit),
                    None => "Center".to_string(),
                };
                Prompt::new("Enter plot offset (x,y)", Accept::TEXT).kw(&["Center"]).default(now)
            }
            Ask::Styles => question("Plot with plot styles?", page.is_some_and(|p| !forja_doc::no_plot_style_table(&p.plot_style_table))),
            Ask::Table => {
                let now = page.map(|p| p.plot_style_table).filter(|t| !forja_doc::no_plot_style_table(t));
                Prompt::new("Enter plot style table name, . for none", Accept::TEXT).kw(&["?"]).default(now.unwrap_or_else(|| ".".into()))
            }
            Ask::Lineweights => question("Plot with lineweights?", page.is_none_or(|p| p.lineweights)),
            Ask::File => Prompt::new("Enter file name for the plot", Accept::TEXT).default(self.default_file(s)),
            Ask::Save => question("Save changes to page setup?", false),
            Ask::Proceed => question("Proceed with plot?", true),
        }
    }

    fn input(&mut self, s: &mut Session, input: Input) -> Result<Step> {
        if matches!(input, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        let asked = self.ask;
        if !self.take(s, &input)? {
            return Ok(Step::Continue);
        }
        match self.after(asked) {
            Some(next) => {
                self.ask = next;
                Ok(Step::Continue)
            }
            None => {
                if !self.plot {
                    self.apply_page_setup(s)?;
                }
                Ok(Step::Done)
            }
        }
    }
}
