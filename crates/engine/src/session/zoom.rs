use super::{Bounds2, Result, Session, Space, Vec2, View};

impl Session {
    // ---------------- views ----------------

    /// The limits of the space being edited: the sheet in paper space, else LIMMIN/LIMMAX.
    pub fn zoom_limits(&self) -> Result<Bounds2> {
        let d = self.doc()?;
        if let Space::Paper(name) = self.space()
            && let Some(sheet) = forja_render::sheet(d, &name)
        {
            return Ok(sheet.bounds());
        }
        let lo = d.header.point("LIMMIN").map(|p| p.xy()).unwrap_or(Vec2::ZERO);
        let hi = d.header.point("LIMMAX").map(|p| p.xy()).unwrap_or(Vec2::new(12.0, 9.0));
        Ok(Bounds2::new(lo, hi))
    }

    pub fn zoom_extents(&mut self) -> Result<()> {
        let space = self.space();
        let mut ext = self.doc()?.extents(&space);
        // The Block Editor shows a dynamic block's parameters and actions too.
        if let Some(elements) = self.state()?.block_author_elements() {
            elements.points().into_iter().for_each(|p| ext.add(p));
        }
        let ext = if ext.is_empty() { self.zoom_limits()? } else { ext };
        self.fit_box(ext, 1.05, 1e-6)
    }

    /// Set the view ZOOM works on so that `b`, `margin` times as large, fits what the interface
    /// leaves free of it.
    pub(crate) fn fit_box(&mut self, b: Bounds2, margin: f64, least: f64) -> Result<()> {
        let (w, h) = (self.viewport_px.0.max(1.0), self.viewport_px.1.max(1.0));
        let covered = self.covered_px;
        let st = self.state_mut()?;
        // A twisted view fits the box the bounds make on screen.
        let twist = st.zoom_frame().twist;
        let (center, bw, bh) = View::twisted_box(b, twist);
        // Zooming inside a layout viewport fits that viewport, which has its own proportions.
        let [top, right, bottom, left] = covered;
        let (free_w, free_h) = (w - left - right, h - top - bottom);
        // On a window so small that the interface covers most of it, the whole viewport is used.
        if st.zoom_viewport().is_none() && free_w >= w * 0.4 && free_h >= h * 0.4 {
            let px = (bh / free_h).max(bw / free_w).max(least / h) * margin;
            let shift = Vec2::new(right - left, top - bottom) * (px / 2.0);
            st.set_zoom_frame(View { center: center + shift.rotate(-twist), height: px * h, twist });
        } else {
            let aspect = st.zoom_aspect(w / h);
            st.set_zoom_frame(View { center, height: bh.max(bw / aspect.max(1e-6)).max(least) * margin, twist });
        }
        Ok(())
    }

    /// Zoom by `factor` (> 1 zooms in) keeping `about` fixed on screen.
    pub fn zoom_about(&mut self, factor: f64, about: Vec2) -> Result<()> {
        if !(factor.is_finite() && factor > 0.0) {
            return Ok(());
        }
        let st = self.state_mut()?;
        let v = st.view();
        let h = (v.height / factor).clamp(1e-9, 1e12);
        let k = h / v.height;
        let c = about + (v.center - about) * k;
        st.set_view_quiet(View { center: c, height: h, twist: v.twist });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the interface covers stays clear of the drawing, whichever way the view is turned.
    #[test]
    fn extents_fit_the_room_the_interface_leaves() {
        for twist in [0.0, 0.5] {
            let mut s = Session::new();
            s.execute("line", &serde_json::json!({ "points": [[0, 0], [100, 50]] })).unwrap();
            s.viewport_px = (1000.0, 800.0);
            s.covered_px = [30.0, 200.0, 90.0, 0.0];
            let mut view = s.state().unwrap().view();
            view.twist = twist;
            s.state_mut().unwrap().set_view(view);
            s.zoom_extents().unwrap();
            let v = s.state().unwrap().view();
            let px = v.height / 800.0;
            for corner in [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)] {
                let from = (Vec2::new(corner.0, corner.1) - v.center).rotate(v.twist);
                let at = (500.0 + from.x / px, 400.0 - from.y / px);
                assert!(at.0 >= 0.0 && at.0 <= 800.0 && at.1 >= 30.0 && at.1 <= 710.0, "{twist}: {corner:?} at {at:?}");
            }
        }
    }

    /// A window with hardly any room left uses all of it.
    #[test]
    fn a_window_mostly_covered_is_used_whole() {
        let mut s = Session::new();
        s.execute("line", &serde_json::json!({ "points": [[0, 0], [100, 50]] })).unwrap();
        s.viewport_px = (300.0, 200.0);
        s.zoom_extents().unwrap();
        let whole = s.state().unwrap().view();
        s.covered_px = [30.0, 0.0, 120.0, 0.0];
        s.zoom_extents().unwrap();
        let view = s.state().unwrap().view();
        assert!(view.center.near(whole.center, 1e-9) && (view.height - whole.height).abs() < 1e-9, "{view:?} {whole:?}");
    }
}
