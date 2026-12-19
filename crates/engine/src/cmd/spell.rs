//! SPELL: find misspelled words in TEXT and MTEXT, and fix them.
//!
//! The checking is `nodalia-proof`'s: English against the SCOWL dictionary when it was embedded
//! at build time (else an installed English Hunspell dictionary, else the Moby word list built
//! into the crate), other languages against an installed Hunspell dictionary. A language with no
//! dictionary reports nothing, and says so. Only the words are checked: the formatting codes of an
//! MTEXT and the `%%` codes of a TEXT are not text and are never touched by a fix.

use std::collections::HashMap;

use forja_doc::{EntityKind, Handle};
use nodalia_proof::{IssueKind, ProofLang};
use serde_json::{Value, json};

use super::{CommandSpec, bad, targets};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

const MAX_TEXTS: usize = 200_000;
const MAX_SUGGESTIONS: usize = 5;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("spell", "Check Spelling", run_spell)
            .menu(&["Tools", "Spelling"])
            .alias(&["sp"])
            .params(
                "{handles? (default the selection, else every TEXT and MTEXT in the drawing), language? (BCP 47, default en), ignore? [words] (skipped in this call), add? [words] (added to the user dictionary of this session), \
                 fix? [{word, to, handles?}] (replace every whole-word, case-insensitive match; the capital letters of the old word are kept)} \
                 → {texts, words, misspelled: [{word, count, handles, suggestions}], changed, language, message}",
            )
            .interactive(|_| Ok(Box::new(SpellM::default()))),
    ]
}

fn is_text(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Text(_) | EntityKind::MText(_))
}

/// What the person reads in a TEXT or MTEXT: no formatting codes.
fn plain(k: &EntityKind) -> Option<String> {
    match k {
        EntityKind::Text(t) => {
            let mut runs = Vec::new();
            for (code, run) in pieces(&t.value, false) {
                runs.push(if code { " ".to_string() } else { run });
            }
            Some(runs.concat())
        }
        EntityKind::MText(t) => Some(forja_fonts::plain_mtext(&t.contents)),
        _ => None,
    }
}

/// `raw` cut into (is a code, text) pieces: `%%c`-style codes in a TEXT, `{`, `}`, `\P`, `\fArial|b1;`
/// and the like in an MTEXT. A code is copied as it is; only the other pieces are words.
fn pieces(raw: &str, mtext: bool) -> Vec<(bool, String)> {
    let chars: Vec<char> = raw.chars().collect();
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut run = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let code_len = if mtext {
            match (c, chars.get(i + 1).copied()) {
                ('{' | '}', _) => Some(1),
                ('\\', Some(n)) if "fFcCHQTWApS".contains(n) => {
                    // A code with arguments runs to its semicolon (a stray one ends at the text).
                    let end = chars.iter().skip(i + 2).position(|&x| x == ';').map(|k| i + 2 + k + 1);
                    Some(end.unwrap_or(chars.len()) - i)
                }
                ('\\', Some(_)) => Some(2),
                _ => None,
            }
        } else if c == '%' && chars.get(i + 1) == Some(&'%') && chars.get(i + 2).is_some() {
            Some(3)
        } else {
            None
        };
        match code_len {
            Some(n) => {
                if !run.is_empty() {
                    out.push((false, std::mem::take(&mut run)));
                }
                out.push((true, chars.iter().skip(i).take(n).collect()));
                i += n;
            }
            None => {
                run.push(c);
                i += 1;
            }
        }
    }
    if !run.is_empty() {
        out.push((false, run));
    }
    out
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Replace every whole-word, case-insensitive `from` in `run` by `to`, keeping a capital first letter or an all-capitals word.
fn replace_in_run(run: &str, from: &str, to: &str) -> (String, usize) {
    let chars: Vec<char> = run.chars().collect();
    let target: Vec<char> = from.chars().flat_map(char::to_lowercase).collect();
    let n = from.chars().count();
    let mut out = String::new();
    let mut count = 0;
    let mut i = 0;
    while i < chars.len() {
        let end = i + n;
        let fits = n > 0 && end <= chars.len();
        let slice: &[char] = if fits { chars.get(i..end).unwrap_or(&[]) } else { &[] };
        let same = fits && slice.iter().flat_map(|c| c.to_lowercase()).eq(target.iter().copied());
        let before_ok =
            i == 0 || chars.get(i - 1).is_none_or(|&c| !word_char(c) && !(c == '\'' && i >= 2 && chars.get(i - 2).is_some_and(|&p| word_char(p))));
        let after_ok = chars.get(end).is_none_or(|&c| !word_char(c) && !(c == '\'' && chars.get(end + 1).is_some_and(|&p| word_char(p))));
        if same && before_ok && after_ok {
            let first_up = slice.first().is_some_and(|c| c.is_uppercase());
            let all_up = n > 1 && slice.iter().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
            if all_up {
                out.extend(to.chars().flat_map(char::to_uppercase));
            } else if first_up {
                let mut it = to.chars();
                if let Some(f) = it.next() {
                    out.extend(f.to_uppercase());
                    out.extend(it);
                }
            } else {
                out.push_str(to);
            }
            count += 1;
            i = end;
        } else {
            if let Some(&c) = chars.get(i) {
                out.push(c);
            }
            i += 1;
        }
    }
    (out, count)
}

/// `raw` with every whole-word match of `from` replaced; `None` when there was none.
fn replace_words(raw: &str, mtext: bool, from: &str, to: &str) -> Option<String> {
    let mut total = 0;
    let mut out = String::new();
    for (code, piece) in pieces(raw, mtext) {
        if code {
            out.push_str(&piece);
        } else {
            let (r, n) = replace_in_run(&piece, from, to);
            total += n;
            out.push_str(&r);
        }
    }
    (total > 0).then_some(out)
}

// ---------------- the check ----------------

struct Found {
    word: String,
    count: usize,
    handles: Vec<Handle>,
    suggestions: Vec<String>,
}

/// Every TEXT and MTEXT in the drawing's spaces.
fn all_texts(s: &Session) -> Vec<Handle> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let paper = d.layouts.iter().flat_map(|l| l.entities.iter());
    d.model.iter().chain(paper).filter(|e| is_text(&e.kind)).map(|e| e.handle).collect()
}

fn texts_in(s: &Session, p: &Value) -> Result<Vec<Handle>> {
    let hs = if p.get("handles").is_some() || !s.selection().is_empty() { targets(s, p)? } else { all_texts(s) };
    let d = s.doc()?;
    Ok(hs.into_iter().filter(|h| d.entity(*h).is_some_and(|e| is_text(&e.kind))).take(MAX_TEXTS).collect())
}

fn words_param(p: &Value, key: &str) -> Result<Vec<String>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().map(str::to_string).ok_or_else(|| bad("spell", format!("`{key}` must be a list of words, got {v}"))))
            .collect(),
        Some(v) => Err(bad("spell", format!("`{key}` must be a list of words, got {v}"))),
    }
}

fn language(p: &Value) -> Result<ProofLang> {
    match p.get("language") {
        None | Some(Value::Null) => Ok(ProofLang::from_tag(None)),
        Some(Value::String(t)) => Ok(ProofLang::from_tag(Some(t))),
        Some(v) => Err(bad("spell", format!("`language` must be a BCP 47 tag such as \"en-GB\", got {v}"))),
    }
}

fn check(s: &Session, hs: &[Handle], lang: ProofLang, ignore: &[String]) -> (Vec<Found>, usize) {
    let Ok(d) = s.doc() else { return (Vec::new(), 0) };
    let ignore: Vec<String> = ignore.iter().map(|w| w.to_lowercase()).collect();
    let mut found: Vec<Found> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut words = 0usize;
    for &h in hs {
        let Some(text) = d.entity(h).and_then(|e| plain(&e.kind)) else { continue };
        words += text.split_whitespace().count();
        for issue in nodalia_proof::check_spelling_in(&text, lang) {
            if issue.kind != IssueKind::Spelling {
                continue;
            }
            let Some(word) = text.get(issue.start..issue.end) else { continue };
            let key = word.to_lowercase();
            if ignore.contains(&key) {
                continue;
            }
            let at = *index.entry(key).or_insert_with(|| {
                let mut sug = issue.suggestions.clone();
                if sug.is_empty() {
                    sug = nodalia_proof::suggest_in(word, MAX_SUGGESTIONS, lang);
                }
                sug.truncate(MAX_SUGGESTIONS);
                found.push(Found { word: word.to_string(), count: 0, handles: Vec::new(), suggestions: sug });
                found.len() - 1
            });
            if let Some(f) = found.get_mut(at) {
                f.count += 1;
                if !f.handles.contains(&h) {
                    f.handles.push(h);
                }
            }
        }
    }
    (found, words)
}

/// Apply `word → to` in `hs`; the texts changed.
fn fix_one(s: &mut Session, hs: &[Handle], word: &str, to: &str) -> Result<usize> {
    let mut changed = 0;
    for &h in hs {
        let Some(e) = s.doc()?.entity(h) else { continue };
        let new = match &e.kind {
            EntityKind::Text(t) => replace_words(&t.value, false, word, to),
            EntityKind::MText(t) => replace_words(&t.contents, true, word, to),
            _ => None,
        };
        if let Some(v) = new {
            s.doc_mut()?.modify_entity(h, |e| match &mut e.kind {
                EntityKind::Text(t) => t.value = v.clone(),
                EntityKind::MText(t) => t.contents = v.clone(),
                _ => {}
            })?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn run_spell(s: &mut Session, p: &Value) -> Result<Value> {
    let lang = language(p)?;
    let ignore = words_param(p, "ignore")?;
    for w in words_param(p, "add")? {
        nodalia_proof::add_word(&w);
    }
    let fixes: Vec<(String, String, Option<Value>)> = match p.get("fix") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|f| {
                let word = f.get("word").and_then(Value::as_str).map(str::trim).filter(|w| !w.is_empty());
                let to = f.get("to").and_then(Value::as_str);
                match (word, to) {
                    (Some(w), Some(t)) => Ok((w.to_string(), t.to_string(), f.get("handles").cloned())),
                    _ => Err(bad("spell", "each `fix` needs a non-empty `word` and a `to` (the replacement)")),
                }
            })
            .collect::<Result<_>>()?,
        Some(v) => return Err(bad("spell", format!("`fix` must be a list of {{word, to}}, got {v}"))),
    };
    let hs = texts_in(s, p)?;
    let mut changed = 0;
    for (word, to, only) in &fixes {
        let scope = match only {
            Some(v) => texts_in(s, &json!({ "handles": v }))?,
            None => hs.clone(),
        };
        changed += fix_one(s, &scope, word, &to.chars().take(1000).collect::<String>())?;
    }
    let (found, words) = check(s, &hs, lang, &ignore);
    let proofed = lang.is_proofed();
    let message = if !proofed {
        format!("There is no dictionary for language \"{}\": nothing was checked.", lang.tag())
    } else {
        format!(
            "{} text(s), {words} word(s) checked: {} misspelled{}.",
            hs.len(),
            found.len(),
            if fixes.is_empty() { String::new() } else { format!(", {changed} text(s) changed") }
        )
    };
    let misspelled: Vec<Value> = found
        .iter()
        .map(|f| json!({ "word": f.word, "count": f.count, "handles": f.handles.iter().map(|h| h.hex()).collect::<Vec<_>>(), "suggestions": f.suggestions }))
        .collect();
    Ok(json!({ "texts": hs.len(), "words": words, "misspelled": misspelled, "changed": changed, "language": lang.tag(), "message": message }))
}

// ---------------- typed SPELL ----------------

/// One misspelled word at a time: Change (to the first suggestion), Ignore, Add to the dictionary, or
/// type the replacement. A change applies to every occurrence, as "Change all" does.
#[derive(Default)]
struct SpellM {
    queue: Vec<(String, Vec<String>)>,
    texts: Vec<Handle>,
    changed: usize,
}

impl SpellM {
    fn current(&self) -> Option<&(String, Vec<String>)> {
        self.queue.first()
    }
}

impl Interactive for SpellM {
    fn name(&self) -> &'static str {
        "SPELL"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let lang = ProofLang::from_tag(None);
        self.texts = texts_in(s, &json!({}))?;
        let (found, words) = check(s, &self.texts, lang, &[]);
        self.queue = found.into_iter().map(|f| (f.word, f.suggestions)).collect();
        if self.queue.is_empty() {
            s.echo(format!("Spelling check complete: {} text(s), {words} word(s), nothing misspelled.", self.texts.len()));
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match self.current() {
            Some((w, sug)) if sug.is_empty() => Prompt::new(format!("Misspelled \"{w}\" (no suggestions). Enter the correction or"), Accept::TEXT)
                .kw(&["Ignore", "Add"])
                .default("Ignore"),
            Some((w, sug)) => Prompt::new(format!("Misspelled \"{w}\" (suggested: {}). Enter the correction or", sug.join(", ")), Accept::TEXT)
                .kw(&["Change", "Ignore", "Add"])
                .default("Ignore"),
            None => Prompt::new("", Accept::TEXT),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let Some((word, sug)) = self.current().cloned() else { return Ok(Step::Done) };
        let replacement = match i {
            Input::Enter => None,
            Input::Keyword(k) if k == "Ignore" => None,
            Input::Keyword(k) if k == "Add" => {
                nodalia_proof::add_word(&word);
                None
            }
            Input::Keyword(k) if k == "Change" => sug.first().cloned(),
            Input::Text(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => return Ok(Step::Continue),
        };
        if let Some(to) = replacement {
            match fix_one(s, &self.texts, &word, &to) {
                Ok(n) => self.changed += n,
                Err(EngineError::BadParams { msg, .. }) => return Err(EngineError::Other(msg)),
                Err(e) => return Err(e),
            }
        }
        self.queue.remove(0);
        if self.queue.is_empty() {
            s.echo(format!("Spelling check complete: {} text(s) changed.", self.changed));
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
}
