//! -ATTEDIT one at a time: the questions about where an attribute's text is and how it looks
//! (Position, Height, Angle, Style). A multiline attribute's text goes along.

use forja_doc::{Attrib, EntityKind, HAlign, Handle, Text};
use forja_geom::{Mat3, Vec2, norm_angle};

use super::request_baseline;
use crate::cmd::machines::number;
use crate::{Accept, EngineError, Input, Prompt, Result, Session};

/// A question about the current attribute's text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TextAsk {
    Position,
    Height,
    Angle,
    Style,
}

impl TextAsk {
    pub(super) fn of_keyword(k: &str) -> Option<Self> {
        match k {
            "Position" => Some(Self::Position),
            "Height" => Some(Self::Height),
            "Angle" => Some(Self::Angle),
            "Style" => Some(Self::Style),
            _ => None,
        }
    }
}

/// The text of attribute `k` of block reference `h`.
fn text_at(s: &Session, (h, k): (Handle, usize)) -> Option<Text> {
    match &s.doc().ok()?.entity(h)?.kind {
        EntityKind::Insert(i) => i.attribs.get(k).map(|a| a.text.clone()),
        _ => None,
    }
}

fn change(s: &mut Session, (h, k): (Handle, usize), f: impl FnOnce(&mut Attrib)) -> Result<()> {
    s.doc_mut()?.modify_entity(h, |e| {
        if let EntityKind::Insert(ins) = &mut e.kind
            && let Some(a) = ins.attribs.get_mut(k)
        {
            f(a);
        }
    })?;
    Ok(())
}

/// Why `ask` can't change this text, when something else sets what it asks for.
pub(super) fn refusal(s: &Session, at: (Handle, usize), ask: TextAsk) -> Option<&'static str> {
    let t = text_at(s, at)?;
    let fixed = s.doc().ok()?.text_style(&t.style).is_some_and(|st| st.height > 0.0);
    match ask {
        TextAsk::Height if fixed || t.halign == HAlign::Aligned => Some("The height of this text is set by its style or alignment."),
        TextAsk::Angle if matches!(t.halign, HAlign::Aligned | HAlign::Fit) => Some("The angle of this text is set by its alignment points."),
        _ => None,
    }
}

pub(super) fn prompt(s: &Session, at: Option<(Handle, usize)>, ask: TextAsk) -> Prompt {
    let t = at.and_then(|at| text_at(s, at));
    let base = t.as_ref().map(Text::justify_point);
    match ask {
        TextAsk::Position => Prompt::new("Specify new text insertion point", Accept::POINT).default("no change").base_opt(base),
        TextAsk::Height => Prompt::new("Specify new height", Accept::POINT_OR_NUMBER)
            .default(format!("{:.4}", t.as_ref().map_or(0.0, |t| t.height)))
            .base_opt(base)
            .distance(),
        TextAsk::Angle => Prompt::new("Specify new rotation angle", Accept::POINT_OR_NUMBER)
            .default(format!("{:.2}", s.angle_settings().shown(t.as_ref().map_or(0.0, |t| t.rotation)).to_degrees()))
            .base_opt(base),
        TextAsk::Style => Prompt::new("Enter new text style", Accept::TEXT).default(t.map(|t| t.style).unwrap_or_default()),
    }
}

/// Take an answer about attribute `at`; `false` when it was refused (the question comes again).
pub(super) fn answer(s: &mut Session, at: (Handle, usize), ask: TextAsk, i: &Input) -> Result<bool> {
    let Some(t) = text_at(s, at) else { return Ok(true) };
    let base = t.justify_point();
    match (ask, i) {
        // Enter keeps what there is.
        (_, Input::Enter) => {}
        (TextAsk::Position, Input::Point(q)) => move_by(s, at, *q - base)?,
        (TextAsk::Position, _) => return Err(EngineError::Other("Point required.".into())),
        (TextAsk::Height, Input::Point(q)) => resize(s, at, q.dist(base))?,
        (TextAsk::Height, Input::Text(v)) => {
            let v = number(v).ok_or_else(|| EngineError::Other("Requires numeric distance or second point.".into()))?;
            resize(s, at, v)?;
        }
        (TextAsk::Angle, Input::Point(q)) => turn(s, at, base.angle_to(*q))?,
        (TextAsk::Angle, Input::Text(v)) => {
            let a = s.angle_settings().direction(v).ok_or_else(|| EngineError::Other("Requires an angle.".into()))?;
            turn(s, at, a)?;
        }
        (TextAsk::Style, Input::Text(name) | Input::Keyword(name)) => {
            let name = name.trim();
            let Some(style) = s.doc()?.text_style(name).map(|st| st.name.clone()) else {
                s.echo(format!("Style \"{name}\" not defined - use STYLE command."));
                return Ok(false);
            };
            change(s, at, |a| {
                if let Some(ml) = &mut a.multiline {
                    ml.mtext.style.clone_from(&style);
                }
                a.text.style = style;
                request_baseline(&mut a.text);
            })?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn move_by(s: &mut Session, at: (Handle, usize), d: Vec2) -> Result<()> {
    let m = Mat3::translate(d);
    change(s, at, |a| {
        for p in std::iter::once(&mut a.text.insert).chain(a.text.align_pt.as_mut()) {
            p.x += d.x;
            p.y += d.y;
        }
        a.transform_multiline(&m);
    })
}

fn resize(s: &mut Session, at: (Handle, usize), height: f64) -> Result<()> {
    if !(height > 0.0 && height.is_finite()) {
        return Err(EngineError::Other("Value must be positive and nonzero.".into()));
    }
    change(s, at, |a| {
        let scale = height / a.text.height;
        if let Some(ml) = &mut a.multiline
            && scale.is_finite()
        {
            ml.mtext.height *= scale;
            ml.mtext.width *= scale;
        }
        a.text.height = height;
        request_baseline(&mut a.text);
    })
}

fn turn(s: &mut Session, at: (Handle, usize), angle: f64) -> Result<()> {
    change(s, at, |a| {
        let m = Mat3::rotate_about(a.text.justify_point(), angle - a.text.rotation);
        a.transform_multiline(&m);
        a.text.rotation = norm_angle(angle);
        request_baseline(&mut a.text);
    })
}
