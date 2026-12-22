//! VPMAX and VPMIN: a layout viewport shown over the whole drawing area, to work in model space
//! with room to spare, and put back. The view is the screen's own ([`crate::DocState`]'s
//! `maximized`): panning and zooming there never change the viewport on the sheet.

use forja_doc::{Handle, Space, Viewport};
use serde_json::{Value, json};

use super::viewports::viewport_at;
use super::{layout_viewports, viewports};
use crate::cmd::{CommandSpec, bad, str_param};
use crate::doc_state::Maximized;
use crate::view::usable_view;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step, View};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("vpmax", "Maximize Viewport", run_vpmax)
            .menu(&["View", "Viewports", "Maximize Viewport"])
            .params("{handle?: viewport (default: the active or selected one, or the layout's only one)} → {viewport} (its view on the sheet stays as it is)")
            .interactive(|_| Ok(Box::new(VpmaxM)))
            .noundo(),
        CommandSpec::new("vpmin", "Minimize Viewport", run_vpmin)
            .menu(&["View", "Viewports", "Minimize Viewport"])
            .params("{} (back to the layout after VPMAX) → {viewport}")
            .noundo(),
    ]
}

/// The viewport VPMAX takes without asking: the active one, else the selected one, else the
/// layout's only one.
fn obvious(s: &Session, vps: &[(Handle, Viewport)]) -> Result<Option<Handle>> {
    if let Some((h, _)) = s.state()?.active_viewport() {
        return Ok(Some(h));
    }
    let picked = viewports::viewports_in(s.doc()?, &s.layout_space(), &s.selection());
    Ok(match (picked.as_slice(), vps) {
        ([h], _) | (_, [(h, _)]) => Some(*h),
        _ => None,
    })
}

/// The viewports VPMAX can take; an error where it can't be used.
fn candidates(s: &Session) -> Result<Vec<(Handle, Viewport)>> {
    if s.layout_space() == Space::Model {
        return Err(bad("vpmax", "** Command not allowed in Model Tab **"));
    }
    if s.state()?.is_maximized() {
        return Err(bad("vpmax", "a viewport is already maximized (VPMIN puts it back)"));
    }
    let vps = layout_viewports(s)?;
    if vps.is_empty() { Err(bad("vpmax", "this layout has no viewport to maximize")) } else { Ok(vps) }
}

fn run_vpmax(s: &mut Session, p: &Value) -> Result<Value> {
    let vps = candidates(s)?;
    let h = match str_param(p, "handle").and_then(Handle::parse_hex) {
        Some(h) => h,
        None if p.get("handle").is_some() => return Err(bad("vpmax", "`handle` is not a viewport in this layout")),
        None => obvious(s, &vps)?.ok_or_else(|| bad("vpmax", "the layout has several viewports: `handle` says which one"))?,
    };
    maximize(s, &vps, h)
}

fn maximize(s: &mut Session, vps: &[(Handle, Viewport)], h: Handle) -> Result<Value> {
    let vp = vps.iter().find(|(x, _)| *x == h).map(|(_, v)| v).ok_or_else(|| bad("vpmax", "`handle` is not a viewport in this layout"))?;
    let (w, px) = s.viewport_px;
    let screen = if w.is_finite() && px.is_finite() && w > 0.0 && px > 0.0 { (w / px).clamp(1e-6, 1e6) } else { 1.5 };
    // Everything the viewport shows, and what the rest of the screen has room for.
    let height = vp.view_height * (vp.width / vp.height / screen).max(1.0);
    let view = View { center: vp.view_center, height, twist: vp.view_twist() };
    if !usable_view(&view) {
        return Err(bad("vpmax", "the viewport's view is too large to show"));
    }
    s.pending_window = None;
    let st = s.state_mut()?;
    let from_model = st.active_viewport().is_some_and(|(a, _)| a == h);
    if !from_model {
        st.selection.clear();
    }
    st.mspace = Some(h);
    st.maximized = Some(Maximized { handle: h, view, from_model });
    s.touch();
    Ok(json!({ "viewport": h.hex() }))
}

fn run_vpmin(s: &mut Session, _p: &Value) -> Result<Value> {
    let st = s.state_mut()?;
    let Some(m) = st.maximized().copied() else { return Err(bad("vpmin", "no viewport is maximized")) };
    st.maximized = None;
    if !m.from_model {
        st.mspace = None;
        st.selection.clear();
    }
    s.pending_window = None;
    s.touch();
    Ok(json!({ "viewport": m.handle.hex() }))
}

/// VPMAX typed: the viewport is picked when the layout has several and none is active.
struct VpmaxM;

impl Interactive for VpmaxM {
    fn name(&self) -> &'static str {
        "VPMAX"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let vps = candidates(s)?;
        match obvious(s, &vps)? {
            Some(h) => {
                maximize(s, &vps, h)?;
                Ok(Step::Done)
            }
            None => Ok(Step::Continue),
        }
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Select a viewport to maximize", Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let h = match &i {
            Input::Point(p) => viewport_at(s, *p),
            Input::Pick(hs) => viewports::viewports_in(s.doc()?, &s.layout_space(), hs).first().copied(),
            Input::Enter => return Ok(Step::Done),
            _ => return Ok(Step::Continue),
        };
        let Some(h) = h else {
            s.echo("No viewport found there.");
            return Ok(Step::Continue);
        };
        let vps = candidates(s)?;
        maximize(s, &vps, h)?;
        Ok(Step::Done)
    }
}
