//! DIM, one command for every kind of dimension. A picked line, arc, circle or dimension, or two
//! extension line origins, chooses the kind; the options hand over to the command that does that
//! one job and come back here when it ends.

use super::angular::{AngularM, ArcLenM};
use super::common::{DimText, add_dim, dim, echo_value, pick_at, segment_at};
use super::edit::{DimSpaceM, dims_of};
use super::linear::{ChainM, OrdinateM};
use super::radial::RadialM;
use super::{
    Accept, DimKind, EntityKind, Handle, Input, Interactive, Prompt, Result, Segment, SelOutcome, SelectPhase, Session, Step, Vec2, tedit, v3,
};

#[derive(Default)]
enum State {
    #[default]
    Main,
    Second(Vec2),
    /// Placing a linear dimension, of the picked `line` or between two points.
    Straight {
        line: Option<Handle>,
        a: Vec2,
        b: Vec2,
    },
    /// Placing a radius or diameter dimension of a circle, or of an arc (`arc`).
    Round {
        center: Vec2,
        radius: f64,
        arc: Option<forja_geom::Arc>,
        picked: Vec2,
        diameter: bool,
    },
    Layer,
    DistributeHow,
    Distribute(SelectPhase),
}

#[derive(Default)]
pub(super) struct DimM {
    state: State,
    /// The single-purpose command running inside DIM.
    sub: Option<Box<dyn Interactive>>,
    text: DimText,
    /// The dimensions this command made, for Undo.
    created: Vec<Handle>,
    /// The first handle an entity made by this command can have.
    seed: u64,
}

/// Aligned while the location is within the extents of the two origins (or past them both ways),
/// else along the axis it was pulled away on.
fn straight_kind(a: Vec2, b: Vec2, at: Vec2) -> DimKind {
    let outside_x = at.x < a.x.min(b.x) || at.x > a.x.max(b.x);
    let outside_y = at.y < a.y.min(b.y) || at.y > a.y.max(b.y);
    match (outside_x, outside_y) {
        (true, false) => DimKind::Linear { rotation: std::f64::consts::FRAC_PI_2 },
        (false, true) => DimKind::Linear { rotation: 0.0 },
        _ => DimKind::Aligned,
    }
}

impl DimM {
    fn straight(&self, s: &Session, a: Vec2, b: Vec2, at: Vec2) -> EntityKind {
        self.text.apply(dim(s, straight_kind(a, b, at), at, a, b, Vec2::ZERO, ""))
    }

    fn start(&mut self, s: &mut Session, mut sub: Box<dyn Interactive>) -> Result<()> {
        if sub.begin(s)? == Step::Continue {
            self.sub = Some(sub);
        }
        Ok(())
    }

    /// Remember a dimension made since `before` was the last one.
    fn note(&mut self, s: &Session, before: Option<Handle>) {
        if let Some(h) = s.last_dim
            && s.last_dim != before
            && h.0 >= self.seed
            && !self.created.contains(&h)
        {
            self.created.push(h);
        }
    }

    fn undo(&mut self, s: &mut Session) -> Result<()> {
        while let Some(h) = self.created.pop() {
            if s.doc()?.entity(h).is_some() {
                s.doc_mut()?.remove_entity(h);
                s.last_dim = self.created.last().copied();
                return Ok(());
            }
        }
        s.echo("Nothing to undo.");
        Ok(())
    }

    /// What a point at the first prompt means: the object under it, or an extension line origin
    /// (which an end of a line or arc always is).
    fn pick(&mut self, s: &mut Session, p: Vec2) -> Result<()> {
        let aperture = s.pixel_size() * s.settings.pickbox.max(1.0) * 1.5;
        let found = pick_at(s, p).and_then(|h| Some((h, s.doc().ok()?.entity(h)?.kind.clone())));
        self.state = match found {
            Some((h, EntityKind::Dimension(_))) => return self.start(s, Box::new(tedit::TEditM::on(h))),
            Some((_, EntityKind::Circle(c))) => {
                let center = c.center.xy();
                let picked = center + (p - center).normalized() * c.radius;
                State::Round { center, radius: c.radius, arc: None, picked, diameter: true }
            }
            Some((h, EntityKind::Line(_) | EntityKind::Arc(_) | EntityKind::LwPolyline(_))) => match segment_at(s, h, p) {
                Some(sg) if sg.start().dist(p) <= aperture || sg.end().dist(p) <= aperture => State::Second(p),
                Some(Segment::Line(l)) => State::Straight { line: Some(h), a: l.a, b: l.b },
                Some(Segment::Arc { arc, .. }) => State::Round { center: arc.center, radius: arc.radius, arc: Some(arc), picked: p, diameter: false },
                None => State::Second(p),
            },
            _ => State::Second(p),
        };
        Ok(())
    }

    /// The location of a straight dimension, or a second line to measure the angle to.
    fn place_straight(&mut self, s: &mut Session, line: Option<Handle>, a: Vec2, b: Vec2, at: Vec2) -> Result<()> {
        if let Some(first) = line
            && let Some(second) = pick_at(s, at)
            && let Some(Segment::Line(l)) = segment_at(s, second, at)
            && forja_geom::line_line_infinite(a, b, l.a, l.b).is_some()
        {
            return self.start(s, Box::new(AngularM::with_lines(first, (a, b), second, (l.a, l.b))));
        }
        add_dim(s, self.straight(s, a, b, at))?;
        echo_value(s);
        Ok(())
    }

    fn keyword(&mut self, s: &mut Session, k: &str) -> Result<()> {
        match k {
            "Angular" => self.start(s, Box::new(AngularM::default()))?,
            "Baseline" => self.start(s, Box::new(ChainM::new(s, true)))?,
            "Continue" => self.start(s, Box::new(ChainM::new(s, false)))?,
            "Ordinate" => self.start(s, Box::new(OrdinateM::default()))?,
            "aliGn" => self.start(s, Box::new(DimSpaceM::align()))?,
            "Distribute" => self.state = State::DistributeHow,
            "Layer" => self.state = State::Layer,
            "Undo" => self.undo(s)?,
            _ => {}
        }
        Ok(())
    }

    fn round_keyword(&mut self, s: &mut Session, k: &str) -> Result<()> {
        let State::Round { center, arc, picked, diameter, .. } = &mut self.state else { return Ok(()) };
        let sub: Box<dyn Interactive> = match (k, *arc) {
            ("Radius" | "Diameter", _) => {
                *diameter = k == "Diameter";
                return Ok(());
            }
            ("arcLength", Some(g)) => Box::new(ArcLenM::on(g)),
            ("aNgular", Some(g)) => Box::new(AngularM::on_arc(&g)),
            ("aNgular", None) => Box::new(AngularM::on_circle(*center, *picked)),
            _ => {
                self.text.keyword(k);
                return Ok(());
            }
        };
        self.state = State::Main;
        self.start(s, sub)
    }

    fn layer(&mut self, s: &mut Session, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        if name == "." {
            s.doc_mut()?.header.set_str("DIMLAYER", "");
            return Ok(());
        }
        match s.doc()?.layers.iter().find(|l| l.name.eq_ignore_ascii_case(name)).map(|l| l.name.clone()) {
            Some(layer) => s.doc_mut()?.header.set_str("DIMLAYER", &layer),
            None => s.echo(format!("Cannot find layer \"{name}\".")),
        }
        Ok(())
    }
}

/// Distribute > Equal: the outer two dimension lines stay and the rest go evenly between them.
fn distribute_equal(s: &mut Session, hs: &[Handle]) -> Result<()> {
    let d = s.doc()?;
    let lines: Vec<(Handle, Vec2)> = dims_of(s, hs)
        .into_iter()
        .filter_map(|h| match &d.entity(h)?.kind {
            EntityKind::Dimension(m) if matches!(m.kind, DimKind::Linear { .. } | DimKind::Aligned) => Some((h, m.defpt.xy())),
            _ => None,
        })
        .collect();
    let along = lines.first().and_then(|(h, _)| match &d.entity(*h)?.kind {
        EntityKind::Dimension(m) => Some(match m.kind {
            DimKind::Linear { rotation } => Vec2::from_angle(rotation),
            _ => (m.p14.xy() - m.p13.xy()).normalized(),
        }),
        _ => None,
    });
    let (Some(along), Some(&(_, origin))) = (along, lines.first()) else { return Ok(()) };
    if lines.len() < 3 {
        s.echo("Select at least three linear dimensions.");
        return Ok(());
    }
    let normal = along.perp();
    let mut offsets: Vec<(Handle, f64)> = lines.iter().map(|(h, p)| (*h, (*p - origin).dot(normal))).collect();
    offsets.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (low, high) = (offsets.first().map_or(0.0, |o| o.1), offsets.last().map_or(0.0, |o| o.1));
    let step = (high - low) / (offsets.len().saturating_sub(1).max(1)) as f64;
    let doc = s.doc_mut()?;
    for (i, (h, offset)) in offsets.iter().enumerate() {
        let shift = normal * (low + step * i as f64 - offset);
        doc.modify_entity(*h, |e| {
            if let EntityKind::Dimension(m) = &mut e.kind {
                m.defpt = v3(m.defpt.xy() + shift);
                m.user_text_pos = false;
                m.block = None;
            }
        })?;
    }
    s.echo(format!("{} dimension(s) distributed.", offsets.len()));
    Ok(())
}

impl Interactive for DimM {
    fn name(&self) -> &'static str {
        "DIM"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.seed = s.doc()?.handseed;
        Ok(Step::Continue)
    }
    fn cancelled(&mut self, s: &mut Session) {
        if let Some(sub) = &mut self.sub {
            sub.cancelled(s);
        }
    }
    fn prompt(&self, s: &Session) -> Prompt {
        if let Some(sub) = &self.sub {
            return sub.prompt(s);
        }
        if let Some(p) = self.text.prompt() {
            return p;
        }
        match &self.state {
            State::Main => Prompt::new("Select objects or specify first extension line origin", Accept::POINT).kw(&[
                "Angular",
                "Baseline",
                "Continue",
                "Ordinate",
                "aliGn",
                "Distribute",
                "Layer",
                "Undo",
            ]),
            State::Second(a) => Prompt::new("Specify second extension line origin", Accept::POINT).base(*a),
            State::Straight { line, .. } => {
                let ask = match line {
                    Some(_) => "Specify dimension line location or second line for angle",
                    None => "Specify dimension line location",
                };
                Prompt::new(ask, Accept::POINT).kw(&["Mtext", "Text", "Angle"])
            }
            State::Round { center, arc, diameter, .. } => {
                let ask = if *diameter { "Specify diameter dimension location" } else { "Specify radius dimension location" };
                let other = if *diameter { "Radius" } else { "Diameter" };
                let keywords: &[&str] = match arc {
                    Some(_) => &[other, "arcLength", "aNgular", "Mtext", "Text", "Angle"],
                    None => &[other, "aNgular", "Mtext", "Text", "Angle"],
                };
                Prompt::new(ask, Accept::POINT).kw(keywords).base(*center)
            }
            State::Layer => Prompt::new("Enter dimension layer name or . to use current", Accept::TEXT),
            State::DistributeHow => Prompt::new("Specify how to distribute", Accept::TEXT).kw(&["Equal", "Offset"]).default("Equal"),
            State::Distribute(_) => Prompt::new("Select dimensions to distribute", Accept::SELECT),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let before = s.last_dim;
        if let Some(sub) = &mut self.sub {
            let step = sub.input(s, i)?;
            if step != Step::Continue {
                self.sub = None;
                self.state = State::Main;
            }
            self.note(s, before);
            return Ok(Step::Continue);
        }
        if self.text.answer(s, &i) {
            return Ok(Step::Continue);
        }
        match (std::mem::take(&mut self.state), i) {
            (State::Main, Input::Point(p)) => self.pick(s, p)?,
            (State::Main, Input::Keyword(k)) => self.keyword(s, &k)?,
            (State::Main, Input::Enter) => return Ok(Step::Done),
            (State::Second(a), Input::Point(b)) => self.state = State::Straight { line: None, a, b },
            (State::Straight { line, a, b }, Input::Point(at)) => {
                self.place_straight(s, line, a, b, at)?;
                self.text = DimText::default();
            }
            (st @ State::Straight { .. }, Input::Keyword(k)) => {
                self.state = st;
                self.text.keyword(&k);
            }
            (State::Round { center, radius, diameter, .. }, Input::Point(at)) => {
                let placer = RadialM::with_text(diameter, std::mem::take(&mut self.text));
                add_dim(s, placer.kind(s, center, radius, at))?;
                echo_value(s);
            }
            (st @ State::Round { .. }, Input::Keyword(k)) => {
                self.state = st;
                self.round_keyword(s, &k)?;
            }
            (State::Layer, Input::Text(t) | Input::Keyword(t)) => self.layer(s, &t)?,
            (State::DistributeHow, Input::Keyword(k)) if k == "Offset" => self.start(s, Box::new(DimSpaceM::distribute()))?,
            (State::DistributeHow, Input::Keyword(_) | Input::Enter) => self.state = State::Distribute(SelectPhase::default()),
            (State::Distribute(mut sel), i) => match sel.feed(s, &i)? {
                SelOutcome::More => self.state = State::Distribute(sel),
                SelOutcome::Empty => {}
                SelOutcome::Done(hs) => {
                    distribute_equal(s, &hs)?;
                    s.set_selection(Vec::new());
                }
            },
            // Enter drops the dimension being placed.
            (_, Input::Enter) => self.text = DimText::default(),
            (st, _) => self.state = st,
        }
        self.note(s, before);
        Ok(Step::Continue)
    }
    fn preview(&self, s: &Session, c: Vec2) -> Vec<EntityKind> {
        if let Some(sub) = &self.sub {
            return sub.preview(s, c);
        }
        match &self.state {
            State::Second(a) => vec![crate::cmd::helpers::line(*a, c)],
            State::Straight { a, b, .. } => vec![self.straight(s, *a, *b, c)],
            State::Round { center, radius, diameter, .. } => vec![RadialM::with_text(*diameter, self.text.clone()).kind(s, *center, *radius, c)],
            _ => Vec::new(),
        }
    }
}
