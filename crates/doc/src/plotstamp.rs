//! The plot stamp: a line of text (drawing, layout, date…) that plots put in a corner of the
//! sheet. It belongs to the plot, not to the drawing: nothing here is saved in a drawing file.

use serde::{Deserialize, Serialize};

/// Longest user field and font name (characters).
pub const MAX_STAMP_FIELD: usize = 250;
/// Smallest and largest stamp text (mm).
pub const STAMP_HEIGHT_MM: (f64, f64) = (0.5, 100.0);
/// Largest offset from the corner, either way (mm).
pub const MAX_STAMP_OFFSET_MM: f64 = 5080.0;

/// The corner of the sheet the stamp sits in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StampCorner {
    TopLeft,
    #[default]
    BottomLeft,
    BottomRight,
    TopRight,
}

impl StampCorner {
    pub const ALL: [StampCorner; 4] = [StampCorner::TopLeft, StampCorner::BottomLeft, StampCorner::BottomRight, StampCorner::TopRight];

    pub fn as_str(self) -> &'static str {
        match self {
            StampCorner::TopLeft => "topLeft",
            StampCorner::BottomLeft => "bottomLeft",
            StampCorner::BottomRight => "bottomRight",
            StampCorner::TopRight => "topRight",
        }
    }
    /// From [`StampCorner::as_str`] or the short names TL, BL, BR, TR (any case, spaces ignored).
    pub fn parse(s: &str) -> Option<StampCorner> {
        let n: String = s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_ascii_lowercase();
        match n.as_str() {
            "topleft" | "tl" => Some(StampCorner::TopLeft),
            "bottomleft" | "bl" => Some(StampCorner::BottomLeft),
            "bottomright" | "br" => Some(StampCorner::BottomRight),
            "topright" | "tr" => Some(StampCorner::TopRight),
            _ => None,
        }
    }
}

/// PLOTSTAMP: what the stamp says and where it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlotStamp {
    /// Plots are stamped.
    pub on: bool,
    pub drawing_name: bool,
    pub layout_name: bool,
    pub date_time: bool,
    /// The computer's user name (off by default: a plot is often sent to other people).
    pub login_name: bool,
    pub device_name: bool,
    pub paper_size: bool,
    pub plot_scale: bool,
    pub user1: String,
    pub user2: String,
    pub location: StampCorner,
    /// The text runs up the sheet instead of across it.
    pub vertical: bool,
    pub upside_down: bool,
    /// Distance from the corner into the sheet (mm, x then y).
    pub offset: [f64; 2],
    /// Measure from the paper's corner instead of the printable area's.
    pub from_paper_border: bool,
    pub font: String,
    /// Text height (mm).
    pub height: f64,
    /// One line; otherwise the text wraps after the third field.
    pub single_line: bool,
}

impl Default for PlotStamp {
    fn default() -> Self {
        PlotStamp {
            on: false,
            drawing_name: true,
            layout_name: true,
            date_time: true,
            login_name: false,
            device_name: false,
            paper_size: false,
            plot_scale: false,
            user1: String::new(),
            user2: String::new(),
            location: StampCorner::BottomLeft,
            vertical: false,
            upside_down: false,
            offset: [0.0, 0.0],
            from_paper_border: false,
            font: "Forja Stroke".into(),
            height: 2.5,
            single_line: true,
        }
    }
}

/// What a plot tells the stamp about itself. Empty values are left out of the stamp.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StampFacts {
    pub drawing: String,
    pub layout: String,
    pub date_time: String,
    pub login: String,
    pub device: String,
    pub paper: String,
    pub scale: String,
}

/// A stamp for one plot: the settings and what the caller knows about the plot. The plotter adds
/// each sheet's layout, paper and scale.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StampJob {
    pub stamp: PlotStamp,
    pub facts: StampFacts,
}

impl StampJob {
    /// The lines for a sheet: its layout tab, paper name and plot scale (paper units per drawing
    /// unit). A paper the caller named (a device's) wins over the page setup's.
    pub fn lines(&self, layout: &str, paper: &str, scale: f64) -> Vec<String> {
        let mut f = self.facts.clone();
        f.layout = layout.to_string();
        f.scale = stamp_scale(scale);
        if f.paper.is_empty() {
            f.paper = paper.to_string();
        }
        self.stamp.lines(&f)
    }
}

/// One line of printable text, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect::<String>().trim().to_string()
}

impl PlotStamp {
    /// Bring every value into range, so settings read from a file can't break a plot.
    pub fn sane(mut self) -> PlotStamp {
        let d = PlotStamp::default();
        self.user1 = clean(&self.user1, MAX_STAMP_FIELD);
        self.user2 = clean(&self.user2, MAX_STAMP_FIELD);
        self.font = clean(&self.font, MAX_STAMP_FIELD);
        if self.font.is_empty() {
            self.font = d.font;
        }
        self.height = if self.height.is_finite() { self.height.clamp(STAMP_HEIGHT_MM.0, STAMP_HEIGHT_MM.1) } else { d.height };
        self.offset = self.offset.map(|v| if v.is_finite() { v.clamp(-MAX_STAMP_OFFSET_MM, MAX_STAMP_OFFSET_MM) } else { 0.0 });
        self
    }

    /// The stamp's lines for a plot: the chosen fields in order, separated by commas, the user
    /// fields last. None when nothing is chosen.
    pub fn lines(&self, f: &StampFacts) -> Vec<String> {
        let chosen = [
            (self.drawing_name, &f.drawing),
            (self.layout_name, &f.layout),
            (self.date_time, &f.date_time),
            (self.login_name, &f.login),
            (self.device_name, &f.device),
            (self.paper_size, &f.paper),
            (self.plot_scale, &f.scale),
            (true, &self.user1),
            (true, &self.user2),
        ];
        let words: Vec<String> = chosen.iter().filter(|(on, _)| *on).map(|(_, v)| clean(v, 1000)).filter(|v| !v.is_empty()).collect();
        let per_line = if self.single_line { words.len().max(1) } else { 3 };
        let (first, rest) = words.split_at(per_line.min(words.len()));
        [first, rest].iter().filter(|l| !l.is_empty()).map(|l| l.join(", ")).collect()
    }
}

/// A plot scale as the stamp writes it, from paper units per drawing unit: `1:50`, `2:1`.
pub fn stamp_scale(s: f64) -> String {
    if !(s.is_finite() && s > 0.0) {
        return String::new();
    }
    let num = |v: f64| {
        let t = format!("{v:.4}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if s >= 1.0 { format!("{}:1", num(s)) } else { format!("1:{}", num(1.0 / s)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> StampFacts {
        StampFacts {
            drawing: "plan.dwg".into(),
            layout: "Layout1".into(),
            date_time: "2026-12-22 10:00".into(),
            login: "ana".into(),
            device: "Forja PDF".into(),
            paper: "A4".into(),
            scale: "1:50".into(),
        }
    }

    #[test]
    fn the_default_stamp_leaves_the_login_name_out() {
        assert_eq!(PlotStamp::default().lines(&facts()), ["plan.dwg, Layout1, 2026-12-22 10:00"]);
    }

    #[test]
    fn fields_keep_their_order_and_wrap_after_the_third() {
        let all = PlotStamp {
            login_name: true,
            device_name: true,
            paper_size: true,
            plot_scale: true,
            user1: "Rev B".into(),
            user2: " Checked\n".into(),
            single_line: false,
            ..PlotStamp::default()
        };
        assert_eq!(all.lines(&facts()), ["plan.dwg, Layout1, 2026-12-22 10:00", "ana, Forja PDF, A4, 1:50, Rev B, Checked"]);
        // Values the plot doesn't have leave no empty commas behind.
        assert_eq!(all.lines(&StampFacts { paper: "A4".into(), ..StampFacts::default() }), ["A4, Rev B, Checked"]);
        assert!(PlotStamp::default().lines(&StampFacts::default()).is_empty());
    }

    #[test]
    fn hostile_settings_are_brought_into_range() {
        let s =
            PlotStamp { height: f64::NAN, offset: [f64::INFINITY, 1e9], font: "\n".into(), user1: "x".repeat(9999), ..PlotStamp::default() }.sane();
        assert_eq!((s.height, s.offset, s.font.as_str(), s.user1.len()), (2.5, [0.0, MAX_STAMP_OFFSET_MM], "Forja Stroke", MAX_STAMP_FIELD));
        assert_eq!(PlotStamp { height: 0.0, ..PlotStamp::default() }.sane().height, STAMP_HEIGHT_MM.0);
    }

    #[test]
    fn scales_read_as_ratios() {
        for (s, t) in [(1.0, "1:1"), (0.02, "1:50"), (2.0, "2:1"), (0.4, "1:2.5"), (0.0, ""), (f64::NAN, "")] {
            assert_eq!(stamp_scale(s), t);
        }
    }

    #[test]
    fn corners_parse_by_long_and_short_name() {
        for c in StampCorner::ALL {
            assert_eq!(StampCorner::parse(c.as_str()), Some(c));
        }
        assert_eq!(StampCorner::parse("Top right"), Some(StampCorner::TopRight));
        assert_eq!(StampCorner::parse("BL"), Some(StampCorner::BottomLeft));
        assert_eq!(StampCorner::parse("middle"), None);
    }
}
