// SPDX-License-Identifier: MIT OR Apache-2.0
//! PASTESPEC: choose what the clipboard is pasted as. Objects copied in Forja paste as objects or
//! as a block; text copied anywhere pastes as multiline text or, when it is rows of cells from a
//! spreadsheet, as a table.

use forja_doc::{EntityKind, Handle, MText};
use forja_geom::{Mat3, Vec2};
use serde_json::{Value, json};

use super::helpers::v3;
use super::{CommandSpec, bad, clipboard, point_param, str_param, table};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// Longer text is refused instead of making a drawing nobody can open.
const MAX_TEXT: usize = 1 << 20;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("pastespec", "Paste Special...", run_paste)
            .menu(&["Edit", "Paste Special..."])
            .alias(&["pa"])
            .params(
                "{as?: objects|block|text|table (default: the first the clipboard can give), text? (default: the clipboard's text), at?: [x,y]} \
                 → {as, handles}",
            )
            .interactive(|_| Ok(Box::new(PasteSpecM::default()))),
        CommandSpec::new("pastespec.formats", "Paste Special Formats", run_formats)
            .params("{} → {formats}: what the clipboard can be pasted as, the best first")
            .noundo(),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Objects,
    Block,
    Table,
    Text,
}

impl Format {
    /// JSON name and command-line keyword.
    const ALL: [(Format, &'static str, &'static str); 4] = [
        (Format::Objects, "objects", "Objects"),
        (Format::Block, "block", "Block"),
        (Format::Table, "table", "Table"),
        (Format::Text, "text", "TExt"),
    ];
    fn parse(t: &str) -> Option<Format> {
        Self::ALL.iter().find(|(_, id, _)| id.eq_ignore_ascii_case(t.trim())).map(|f| f.0)
    }
    fn id(self) -> &'static str {
        Self::ALL.iter().find(|f| f.0 == self).map_or("", |f| f.1)
    }
}

/// The text without control characters (tabs and line ends stay), its lines ending in `\n`.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

/// `text` as MTEXT contents: its backslashes and braces are characters, not formatting codes.
fn contents(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim_end().chars() {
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

/// Whether the text reads as rows of cells: two columns or more, the same in every row. Only its
/// start is read, because the prompt asks on every frame.
fn is_cells(text: &str) -> bool {
    const LOOK: usize = 4096;
    let start: String = text.trim_end_matches(['\r', '\n']).chars().take(LOOK).collect();
    let mut rows = table::rows_of_cells(&start);
    if rows.len() > 1 && text.chars().nth(LOOK).is_some() {
        rows.pop(); // cut short
    }
    let columns = rows.first().map_or(0, Vec::len);
    columns > 1 && rows.iter().all(|r| r.len() == columns)
}

/// What the clipboard can be pasted as. Text copied after the objects is newer, but the objects
/// are what a drawing pastes first, as in AutoCAD's list.
fn formats(s: &Session) -> Vec<Format> {
    let mut out = Vec::new();
    if !s.clipboard.is_empty() {
        out.extend([Format::Objects, Format::Block]);
    }
    if let Some(t) = s.clipboard_text.as_deref().filter(|t| !t.trim().is_empty()) {
        if is_cells(t) {
            out.push(Format::Table);
        }
        out.push(Format::Text);
    }
    out
}

fn run_formats(s: &mut Session, _p: &Value) -> Result<Value> {
    Ok(json!({ "formats": formats(s).into_iter().map(Format::id).collect::<Vec<_>>() }))
}

/// The object `text` becomes as `f`, at `at`.
fn from_text(s: &Session, f: Format, text: &str, at: Vec2) -> Result<EntityKind> {
    let fail = |m: &str| bad("pastespec", m);
    if text.len() > MAX_TEXT {
        return Err(fail("the text is too long to paste"));
    }
    let text = clean(text);
    if text.trim().is_empty() {
        return Err(fail("there is no text to paste"));
    }
    if f == Format::Table {
        return Ok(EntityKind::Table(table::from_cells(s, &text, at)));
    }
    let h = &s.doc()?.header;
    Ok(EntityKind::MText(MText {
        insert: v3(at),
        height: Some(h.f64("TEXTSIZE", 0.2)).filter(|h| h.is_finite() && *h > 0.0).unwrap_or(0.2),
        width: 0.0,
        attach: 1,
        rotation: 0.0,
        style: h.str("TEXTSTYLE", "Standard"),
        contents: contents(&text),
        line_spacing: 1.0,
        line_spacing_exact: false,
        columns: None,
    }))
}

fn paste(s: &mut Session, f: Format, text: Option<&str>, at: Option<Vec2>) -> Result<Vec<Handle>> {
    match f {
        Format::Objects | Format::Block if s.clipboard.is_empty() => Err(bad("pastespec", "the clipboard holds no objects")),
        Format::Objects => {
            let m = at.map_or(Vec2::ZERO, |p| p - s.clipboard_base);
            clipboard::paste(s, &Mat3::translate(m))
        }
        Format::Block => {
            let at = at.unwrap_or(s.clipboard_base);
            Ok(vec![clipboard::paste_block(s, at)?])
        }
        Format::Table | Format::Text => {
            let text = text.map(str::to_string).or_else(|| s.clipboard_text.clone()).unwrap_or_default();
            let kind = from_text(s, f, &text, at.unwrap_or(Vec2::ZERO))?;
            let h = s.add_entity(kind)?;
            s.set_selection(vec![h]);
            Ok(vec![h])
        }
    }
}

fn run_paste(s: &mut Session, p: &Value) -> Result<Value> {
    let text = str_param(p, "text");
    let f = match p.get("as") {
        Some(v) => v.as_str().and_then(Format::parse).ok_or_else(|| bad("pastespec", "as: objects, block, text or table"))?,
        None if text.is_some() => Format::Text,
        None => formats(s).first().copied().ok_or_else(|| bad("pastespec", "the clipboard is empty"))?,
    };
    let hs = paste(s, f, text, point_param(p, "at"))?;
    Ok(json!({ "as": f.id(), "handles": hs.iter().map(|h| h.hex()).collect::<Vec<_>>() }))
}

/// PASTESPEC typed: the format, then the insertion point.
#[derive(Default)]
struct PasteSpecM {
    format: Option<Format>,
    /// The text as the object it becomes, at the origin: shown under the cursor and then placed.
    text: Option<EntityKind>,
}

impl Interactive for PasteSpecM {
    fn name(&self) -> &'static str {
        "PASTESPEC"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if formats(s).is_empty() {
            s.echo("Clipboard is empty.");
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, s: &Session) -> Prompt {
        if self.format.is_some() {
            return Prompt::new("Specify insertion point", Accept::POINT);
        }
        let have = formats(s);
        let kws: Vec<&str> = Format::ALL.iter().filter(|f| have.contains(&f.0)).map(|f| f.2).collect();
        let p = Prompt::new("Enter an option", Accept::TEXT).kw(&kws);
        match kws.first() {
            Some(k) => p.default(*k),
            None => p,
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let Some(format) = self.format else {
            let prompt = self.prompt(s);
            let kw = match &i {
                Input::Cancel => return Ok(Step::Cancel),
                Input::Enter => prompt.default.clone(),
                Input::Keyword(k) | Input::Text(k) => prompt.match_keyword(k),
                _ => return Ok(Step::Continue),
            };
            let Some(f) = kw.as_deref().and_then(Format::parse) else {
                return Err(crate::EngineError::Other("Invalid option keyword.".into()));
            };
            if matches!(f, Format::Table | Format::Text) {
                let text = s.clipboard_text.clone().unwrap_or_default();
                self.text = Some(from_text(s, f, &text, Vec2::ZERO)?);
            }
            self.format = Some(f);
            return Ok(Step::Continue);
        };
        match (i, &self.text) {
            (Input::Point(at), Some(k)) => {
                let mut k = k.clone();
                k.transform(&Mat3::translate(at));
                let h = s.add_entity(k)?;
                s.set_selection(vec![h]);
                Ok(Step::Done)
            }
            (Input::Point(at), None) => {
                paste(s, format, None, Some(at))?;
                Ok(Step::Done)
            }
            (Input::Enter, _) => Ok(Step::Done),
            (Input::Cancel, _) => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn drag(&self, s: &Session, c: Vec2) -> Option<crate::prompt::Drag> {
        matches!(self.format, Some(Format::Objects | Format::Block)).then(|| crate::prompt::Drag {
            handles: Vec::new(),
            matrix: Mat3::translate(c - s.clipboard_base),
            extra: Vec::new(),
            clipboard: true,
        })
    }
    fn preview(&self, _s: &Session, c: Vec2) -> Vec<EntityKind> {
        self.text
            .iter()
            .map(|k| {
                let mut k = k.clone();
                k.transform(&Mat3::translate(c));
                k
            })
            .collect()
    }
}
