//! Editing attached images: IMAGECLIP, IMAGEADJUST, IMAGEFRAME, IMAGEQUALITY and TRANSPARENCY.
//!
//! All of them change how an image is shown, never its file. The clip boundary, brightness,
//! contrast, fade and transparency belong to one IMAGE entity; the frame and the display quality
//! are settings of the drawing.

use forja_doc::{EntityKind, Handle, Image};
use forja_geom::Vec2;
use serde_json::{Value, json};

use crate::cmd::blocks::xclip::{ClipKind, ClipM, FrameM, FrameSetting, hexes, rectangle, world_boundary};
use crate::cmd::machines::{SelOutcome, SelectPhase};
use crate::cmd::{CommandSpec, bad, bool_or, has_doc, str_param, targets};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

const IMAGEFRAME: FrameSetting = FrameSetting { command: "imageframe", variable: "IMAGEFRAME", default: 1 };

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("imageclip", "Clip Image", run_imageclip)
            .menu(&["Modify", "Clip", "Image"])
            .alias(&["icl"])
            .params("{handles? | handle? (raster images, default the selection), option?: new|on|off|delete|query (default new with a boundary, else query), rectangle?: [[x,y],[x,y]] | points?: [[x,y],…] (3 to 4096, drawing coordinates) | polyline?: handle of a closed polyline, invert?: bool (hide what is inside)} → {handles, option} (query: {clips: [{handle, boundary, enabled, inverted}]})")
            .enabled(has_doc)
            .interactive(|_| Ok(Box::new(ClipM::new(ClipKind::Image)))),
        CommandSpec::new("imageadjust", "Adjust Image", run_imageadjust)
            .menu(&["Modify", "Object", "Image", "Adjust"])
            .alias(&["iad"])
            .params("{handles? | handle? (raster images, default the selection), brightness?: 0..100 (50: as in the file), contrast?: 0..100 (50: as in the file), fade?: 0..100 (0: none, 100: all background)} → {images: [{handle, brightness, contrast, fade}]}")
            .enabled(has_doc)
            .interactive(|_| Ok(Box::new(AdjustM::default()))),
        CommandSpec::new("imagequality", "Image Quality", run_imagequality)
            .menu(&["Modify", "Object", "Image", "Quality"])
            .params("{quality?: high (smoothed; the default) | draft (every pixel a block, on screen only: plots are always high)} → {quality}")
            .enabled(has_doc)
            .interactive(|_| Ok(Box::new(QualityM))),
        CommandSpec::new("transparency", "Image Transparency", run_transparency)
            .menu(&["Modify", "Object", "Image", "Transparency"])
            .params("{handles? | handle? (raster images, default the selection), on: bool (the file's transparent pixels are see-through; off: drawn over white)} → {handles, on}")
            .enabled(has_doc)
            .interactive(|_| Ok(Box::new(TransparencyM::default()))),
        CommandSpec::new("imageframe", "Image Frame", |s, p| IMAGEFRAME.run(s, p))
            .menu(&["Modify", "Object", "Image", "Frame"])
            .params("{value?: 0 (frames hidden) | 1 (shown and plotted; the default) | 2 (shown, not plotted)} → {IMAGEFRAME}")
            .enabled(has_doc)
            .interactive(|_| Ok(Box::new(FrameM(IMAGEFRAME)))),
    ]
}

fn image(s: &Session, h: Handle) -> Option<&Image> {
    match &s.doc().ok()?.entity(h)?.kind {
        EntityKind::Image(i) => Some(i),
        _ => None,
    }
}

/// The raster images among `hs`, each once; other objects are ignored.
pub(in crate::cmd) fn images_among(s: &Session, hs: &[Handle]) -> Vec<Handle> {
    let mut seen = std::collections::HashSet::new();
    hs.iter().copied().filter(|h| seen.insert(*h) && image(s, *h).is_some()).collect()
}

/// Whether `h` is an image with a clip boundary, applied or not.
pub(in crate::cmd) fn has_clip(s: &Session, h: Handle) -> bool {
    image(s, h).is_some_and(|i| i.clip_polygon().is_some() && !whole(i))
}

/// The boundary files hold for an image that was never clipped: its own edges, not applied.
fn whole(i: &Image) -> bool {
    let edges = [Vec2::new(-0.5, -0.5), Vec2::new(i.size.x - 0.5, i.size.y - 0.5)];
    let close = |a: &Vec2, b: &Vec2| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6;
    !i.clipping && i.clip.len() == 2 && i.clip.iter().zip(&edges).all(|(a, b)| close(a, b))
}

/// The images a JSON call names; an error when there are none.
fn chosen(cmd: &str, s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = images_among(s, &targets(s, p)?);
    if hs.is_empty() { Err(bad(cmd, "select raster images")) } else { Ok(hs) }
}

/// Change each of the images `hs`.
fn change(cmd: &str, s: &mut Session, hs: &[Handle], f: impl Fn(Handle, &mut Image)) -> Result<()> {
    for h in hs {
        s.doc_mut()?
            .modify_entity(*h, |e| {
                if let EntityKind::Image(i) = &mut e.kind {
                    f(*h, i);
                }
            })
            .map_err(|e| bad(cmd, e.to_string()))?;
    }
    Ok(())
}

// ---------------- IMAGECLIP ----------------

pub(in crate::cmd) fn run_imageclip(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "imageclip";
    let hs = chosen(CMD, s, p)?;
    let has_boundary = ["rectangle", "points", "polyline"].iter().any(|k| p.get(*k).is_some());
    let option = str_param(p, "option").map(str::to_ascii_lowercase).unwrap_or_else(|| if has_boundary { "new".into() } else { "query".into() });
    match option.as_str() {
        "new" | "n" => {
            let (world, rect) = world_boundary(CMD, s, p)?;
            let outline = match world.as_slice() {
                [a, b] if rect => rectangle(*a, *b),
                points => points.to_vec(),
            };
            if forja_render::clip::PolyClip::new(&outline).is_none() {
                return Err(bad(CMD, "the clipping boundary encloses no area"));
            }
            // Every image is checked before any changes: an error leaves the drawing as it was.
            let clips = hs.iter().filter_map(|h| Some((*h, image(s, *h)?))).map(|(h, i)| Ok((h, boundary_on(i, &outline, rect)?)));
            let clips: std::collections::HashMap<Handle, Vec<Vec2>> = clips.collect::<Result<_>>()?;
            let invert = bool_or(p, "invert", false);
            change(CMD, s, &hs, |h, i| {
                if let Some(c) = clips.get(&h) {
                    i.clip.clone_from(c);
                    i.clipping = true;
                    i.clip_inverted = invert;
                }
            })?;
            return Ok(json!({ "handles": hexes(&hs), "option": "new" }));
        }
        "on" | "off" => {
            if !hs.iter().all(|h| has_clip(s, *h)) {
                return Err(bad(CMD, "no clipping boundary on the selected image"));
            }
            change(CMD, s, &hs, |_, i| i.clipping = option == "on")?;
        }
        "delete" | "d" => change(CMD, s, &hs, |_, i| {
            i.clip.clear();
            i.clipping = false;
            i.clip_inverted = false;
        })?,
        "query" | "?" => {
            let clips = hs.iter().filter_map(|h| Some((*h, image(s, *h)?))).map(|(h, i)| {
                let mut boundary: Vec<[f64; 2]> =
                    i.clip_polygon().filter(|_| has_clip(s, h)).unwrap_or_default().into_iter().map(|q| i.place(q)).map(|p| [p.x, p.y]).collect();
                // Polygons are kept closed: the last point repeats the first.
                if boundary.len() > 3 && boundary.first() == boundary.last() {
                    boundary.pop();
                }
                let shown = if boundary.is_empty() { Value::Null } else { json!(boundary) };
                json!({ "handle": h.hex(), "boundary": shown, "enabled": i.clipping, "inverted": i.clip_inverted })
            });
            return Ok(json!({ "clips": clips.collect::<Vec<_>>() }));
        }
        o => return Err(bad(CMD, format!("unknown option \"{o}\" (new, on, off, delete or query)"))),
    }
    Ok(json!({ "handles": hexes(&hs), "option": option }))
}

/// `outline` (drawing coordinates) as the clip boundary of image `i`: two corners when it is a
/// rectangle along the image's own edges, else a closed polygon.
fn boundary_on(i: &Image, outline: &[Vec2], rect: bool) -> Result<Vec<Vec2>> {
    const CMD: &str = "imageclip";
    let mut points: Vec<Vec2> =
        outline.iter().map(|q| i.pixel_at(*q).ok_or_else(|| bad(CMD, "an image without width or height can't be clipped"))).collect::<Result<_>>()?;
    let area = forja_geom::Bounds2::from_points(points.iter().copied());
    let image = forja_geom::Bounds2::new(Vec2::new(-0.5, -0.5), Vec2::new(i.size.x - 0.5, i.size.y - 0.5));
    let common = area.intersection(&image);
    if common.is_empty() || common.width() <= 0.0 || common.height() <= 0.0 {
        return Err(bad(CMD, "the clipping boundary lies outside the image"));
    }
    // The sides of a rectangle picked in the drawing follow the image's edges when it is upright.
    let upright = i.u.y.abs().min(i.u.x.abs()) <= 1e-9 * i.u.xy().len() && i.v.y.abs().min(i.v.x.abs()) <= 1e-9 * i.v.xy().len();
    if rect && upright {
        return Ok(vec![area.min, area.max]);
    }
    points.extend(points.first().copied());
    Ok(points)
}

// ---------------- IMAGEADJUST ----------------

/// The settings IMAGEADJUST changes: name, value of an untouched image, where it is.
type Adjustment = (&'static str, u8, fn(&mut Image) -> &mut u8);

const ADJUSTMENTS: [Adjustment; 3] = [("contrast", 50, |i| &mut i.contrast), ("fade", 0, |i| &mut i.fade), ("brightness", 50, |i| &mut i.brightness)];

fn percent(v: &Value) -> Option<u8> {
    let v = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    (v.is_finite() && (0.0..=100.0).contains(&v)).then(|| v.round() as u8)
}

/// Where a setting is in an image and the value it gets.
pub(in crate::cmd) type Adjusted = (fn(&mut Image) -> &mut u8, u8);

/// The brightness, contrast and fade a JSON call gives.
fn adjustments(cmd: &str, p: &Value) -> Result<Vec<Adjusted>> {
    let mut set = Vec::new();
    for (name, _, field) in ADJUSTMENTS {
        if let Some(v) = p.get(name).filter(|v| !v.is_null()) {
            set.push((field, percent(v).ok_or_else(|| bad(cmd, format!("`{name}` must be a number from 0 to 100")))?));
        }
    }
    Ok(set)
}

/// What `properties.set` changes of an image.
pub(in crate::cmd) struct ImageProperties {
    adjusted: Vec<Adjusted>,
    show: Option<bool>,
    clipped: Option<bool>,
    transparent: Option<bool>,
}

impl ImageProperties {
    pub(in crate::cmd) fn from_json(cmd: &str, p: &Value) -> Result<ImageProperties> {
        let flag = |key: &str| p.get(key).and_then(Value::as_bool);
        Ok(ImageProperties {
            adjusted: adjustments(cmd, p)?,
            show: flag("showImage"),
            clipped: flag("showClipped"),
            transparent: flag("backgroundTransparency"),
        })
    }

    pub(in crate::cmd) fn apply(&self, i: &mut Image) {
        for (field, v) in &self.adjusted {
            *field(i) = *v;
        }
        for (bit, on) in [(Image::SHOWN, self.show), (Image::TRANSPARENT, self.transparent)] {
            match on {
                Some(true) => i.display |= bit,
                Some(false) => i.display &= !bit,
                None => {}
            }
        }
        if let Some(on) = self.clipped {
            i.clipping = on && !i.clip.is_empty();
        }
    }
}

fn run_imageadjust(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "imageadjust";
    let hs = chosen(CMD, s, p)?;
    let set = adjustments(CMD, p)?;
    if !set.is_empty() {
        change(CMD, s, &hs, |_, i| set.iter().for_each(|(field, v)| *field(i) = *v))?;
    }
    let rows = hs.iter().filter_map(|h| {
        let i = image(s, *h)?;
        Some(json!({ "handle": h.hex(), "brightness": i.brightness, "contrast": i.contrast, "fade": i.fade }))
    });
    Ok(json!({ "images": rows.collect::<Vec<_>>() }))
}

/// Select images, choose one of the three settings, give its value.
#[derive(Default)]
struct AdjustM {
    sel: SelectPhase,
    images: Vec<Handle>,
    choice: Option<Adjustment>,
}

impl AdjustM {
    fn selected(&mut self, s: &mut Session, hs: &[Handle]) -> Result<Step> {
        self.images = images_among(s, hs);
        if self.images.is_empty() {
            s.echo("No raster images selected.");
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }

    /// One image's own value, or the one an untouched image has for several.
    fn now(&self, s: &Session, (_, untouched, field): Adjustment) -> u8 {
        match self.images.as_slice() {
            [h] => image(s, *h).cloned().map_or(untouched, |mut i| *field(&mut i)),
            _ => untouched,
        }
    }
}

impl Interactive for AdjustM {
    fn name(&self) -> &'static str {
        "IMAGEADJUST"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            let hs = self.sel.picked.clone();
            return self.selected(s, &hs);
        }
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match self.choice {
            _ if self.images.is_empty() => self.sel.prompt(),
            None => Prompt::new("Enter image option", Accept::TEXT).kw(&["Contrast", "Fade", "Brightness"]).default("Brightness"),
            Some(a) => Prompt::new(format!("Enter {} value (0-100)", a.0), Accept::TEXT).default(self.now(s, a).to_string()),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        if self.images.is_empty() {
            return match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => self.selected(s, &hs),
            };
        }
        let typed = match i {
            Input::Text(t) | Input::Keyword(t) => t.trim().to_ascii_lowercase(),
            Input::Enter => String::new(),
            _ => return Ok(Step::Continue),
        };
        let Some(a) = self.choice else {
            let wanted = if typed.is_empty() { "brightness" } else { typed.as_str() };
            self.choice = ADJUSTMENTS.into_iter().find(|(name, _, _)| name.starts_with(wanted));
            if self.choice.is_none() {
                s.echo("Invalid option keyword.");
            }
            return Ok(Step::Continue);
        };
        let value = if typed.is_empty() { json!(self.now(s, a)) } else { json!(typed) };
        if percent(&value).is_none() {
            s.echo("Requires a value between 0 and 100.");
            return Ok(Step::Continue);
        }
        run_imageadjust(s, &json!({ "handles": hexes(&self.images), a.0: value }))?;
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

// ---------------- IMAGEQUALITY ----------------

fn quality(s: &Session) -> &'static str {
    if s.doc().map_or(1, |d| d.header.i64(forja_render::IMAGE_QUALITY, 1)) == 0 { "draft" } else { "high" }
}

fn run_imagequality(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(q) = p.get("quality").filter(|q| !q.is_null()) {
        let v = match q.as_str().map(|q| q.trim().to_ascii_lowercase()).as_deref() {
            Some("high" | "h") => 1,
            Some("draft" | "d") => 0,
            _ => return Err(bad("imagequality", "`quality` must be high or draft")),
        };
        s.doc_mut()?.header.set_i64(forja_render::IMAGE_QUALITY, v);
    }
    Ok(json!({ "quality": quality(s) }))
}

struct QualityM;

impl Interactive for QualityM {
    fn name(&self) -> &'static str {
        "IMAGEQUALITY"
    }
    fn prompt(&self, s: &Session) -> Prompt {
        let now = if quality(s) == "draft" { "Draft" } else { "High" };
        Prompt::new("Enter image quality setting", Accept::TEXT).kw(&["High", "Draft"]).default(now)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => Ok(Step::Done),
            Input::Text(t) | Input::Keyword(t) => match run_imagequality(s, &json!({ "quality": t })) {
                Ok(_) => Ok(Step::Done),
                Err(_) => {
                    s.echo("Invalid option keyword.");
                    Ok(Step::Continue)
                }
            },
            _ => Ok(Step::Continue),
        }
    }
}

// ---------------- TRANSPARENCY ----------------

fn run_transparency(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "transparency";
    let hs = chosen(CMD, s, p)?;
    let on = p.get("on").and_then(Value::as_bool).ok_or_else(|| bad(CMD, "`on` (true or false) is required"))?;
    change(CMD, s, &hs, |_, i| if on { i.display |= Image::TRANSPARENT } else { i.display &= !Image::TRANSPARENT })?;
    Ok(json!({ "handles": hexes(&hs), "on": on }))
}

#[derive(Default)]
struct TransparencyM {
    sel: SelectPhase,
    images: Vec<Handle>,
}

impl TransparencyM {
    fn selected(&mut self, s: &mut Session, hs: &[Handle]) -> Result<Step> {
        self.images = images_among(s, hs);
        if self.images.is_empty() {
            s.echo("No raster images selected.");
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }

    fn now(&self, s: &Session) -> bool {
        self.images.first().and_then(|h| image(s, *h)).is_some_and(|i| i.display & Image::TRANSPARENT != 0)
    }
}

impl Interactive for TransparencyM {
    fn name(&self) -> &'static str {
        "TRANSPARENCY"
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            let hs = self.sel.picked.clone();
            return self.selected(s, &hs);
        }
        Ok(Step::Continue)
    }

    fn prompt(&self, s: &Session) -> Prompt {
        if self.images.is_empty() {
            return self.sel.prompt();
        }
        Prompt::new("Enter transparency mode", Accept::TEXT).kw(&["ON", "OFF"]).default(if self.now(s) { "ON" } else { "OFF" })
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        if self.images.is_empty() {
            return match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => self.selected(s, &hs),
            };
        }
        let on = match i {
            Input::Enter => self.now(s),
            Input::Text(t) | Input::Keyword(t) => match t.trim().to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => {
                    s.echo("Invalid option keyword.");
                    return Ok(Step::Continue);
                }
            },
            _ => return Ok(Step::Continue),
        };
        run_transparency(s, &json!({ "handles": hexes(&self.images), "on": on }))?;
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}
