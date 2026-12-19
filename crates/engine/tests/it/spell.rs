//! SPELL: find misspelled words in TEXT and MTEXT and fix them.

use forja_engine::Session;
use forja_engine::doc::{EntityKind, Handle};
use serde_json::{Value, json};

fn text_of(s: &Session, h: &str) -> String {
    let d = s.doc().unwrap();
    match &d.entity(Handle::parse_hex(h).unwrap()).unwrap().kind {
        EntityKind::Text(t) => t.value.clone(),
        EntityKind::MText(t) => t.contents.clone(),
        other => panic!("not text: {}", other.type_name()),
    }
}

fn made(r: &Value) -> String {
    r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap().to_string()
}

fn put(s: &mut Session, id: &str, at: [i32; 2], text: &str) -> String {
    made(&s.execute(id, &json!({ "at": at, "text": text, "height": 2.5 })).unwrap())
}

#[test]
fn spell_reports_misspelled_words_with_suggestions() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "Please recieve the plan");
    let _ok = put(&mut s, "text", [0, 5], "Everything here is spelled well");
    let r = s.execute("spell", &json!({})).unwrap();
    assert_eq!(r["texts"], 2);
    let w = &r["misspelled"].as_array().unwrap();
    assert_eq!(w.len(), 1, "{r}");
    assert_eq!(w[0]["word"], "recieve");
    assert_eq!(w[0]["handles"][0], a.as_str());
    assert!(w[0]["suggestions"].as_array().unwrap().iter().any(|x| x == "receive"), "{r}");
    // Reporting changes nothing.
    assert_eq!(text_of(&s, &a), "Please recieve the plan");
}

#[test]
fn spell_reads_mtext_without_its_formatting_codes() {
    let mut s = Session::new();
    let h = put(&mut s, "mtext", [0, 0], "{\\fArial|b1;Bold} teh note\\Pnext line");
    let r = s.execute("spell", &json!({ "handles": [h] })).unwrap();
    let words: Vec<_> = r["misspelled"].as_array().unwrap().iter().map(|w| w["word"].as_str().unwrap().to_string()).collect();
    assert_eq!(words, vec!["teh"], "{r}");
}

#[test]
fn fix_replaces_every_whole_word_and_leaves_codes_alone() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "teh plan and tehran");
    let m = put(&mut s, "mtext", [0, 5], "{\\f teh|b1;teh} teh end");
    let r = s.execute("spell", &json!({ "fix": [{ "word": "teh", "to": "the" }] })).unwrap();
    assert_eq!(r["changed"], 2, "{r}");
    assert_eq!(text_of(&s, &a), "the plan and tehran");
    // The font name inside the code is not text.
    assert_eq!(text_of(&s, &m), "{\\f teh|b1;the} the end");
}

#[test]
fn fix_keeps_the_capital_of_the_word_it_replaces() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "Teh plan");
    s.execute("spell", &json!({ "fix": [{ "word": "teh", "to": "the" }] })).unwrap();
    assert_eq!(text_of(&s, &a), "The plan");
}

#[test]
fn fix_is_undone_in_one_step() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "teh plan");
    s.execute("spell", &json!({ "fix": [{ "word": "teh", "to": "the" }] })).unwrap();
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(text_of(&s, &a), "teh plan");
}

#[test]
fn ignored_and_added_words_are_not_reported_again() {
    let mut s = Session::new();
    put(&mut s, "text", [0, 0], "Forjaplan zzqx");
    let r = s.execute("spell", &json!({ "ignore": ["zzqx"] })).unwrap();
    let words: Vec<_> = r["misspelled"].as_array().unwrap().iter().map(|w| w["word"].as_str().unwrap().to_string()).collect();
    assert_eq!(words, vec!["Forjaplan"], "{r}");
}

#[test]
fn a_language_without_a_dictionary_reports_nothing_and_says_so() {
    let mut s = Session::new();
    put(&mut s, "text", [0, 0], "teh plan");
    let r = s.execute("spell", &json!({ "language": "x-none" })).unwrap();
    assert_eq!(r["misspelled"].as_array().unwrap().len(), 0);
    assert!(r["message"].as_str().unwrap().contains("no dictionary"), "{r}");
}

#[test]
fn hostile_params_are_errors_not_panics() {
    let mut s = Session::new();
    put(&mut s, "text", [0, 0], "teh");
    for p in [
        json!({ "fix": "x" }),
        json!({ "fix": [{ "word": "", "to": "the" }] }),
        json!({ "fix": [{ "word": "teh" }] }),
        json!({ "handles": ["zz"] }),
        json!({ "language": 5 }),
        json!({ "ignore": 3 }),
    ] {
        assert!(s.execute("spell", &p).is_err(), "{p}");
    }
}

#[test]
fn an_added_word_is_known_from_then_on() {
    let mut s = Session::new();
    put(&mut s, "text", [0, 0], "Qzvortex plan");
    let before = s.execute("spell", &json!({})).unwrap();
    assert_eq!(before["misspelled"][0]["word"], "Qzvortex", "{before}");
    let after = s.execute("spell", &json!({ "add": ["Qzvortex"] })).unwrap();
    assert_eq!(after["misspelled"].as_array().unwrap().len(), 0, "{after}");
}

#[test]
fn typed_spell_changes_one_word_everywhere_and_ignores_another() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "teh plan and teh section");
    let b = put(&mut s, "text", [0, 5], "a zzwq mark");
    s.script("SPELL\n").unwrap();
    assert!(s.running.is_some(), "asks about the first word");
    s.script("Change\n").unwrap();
    assert_eq!(text_of(&s, &a), "the plan and the section");
    // The second word has no suggestion worth taking: Enter leaves it.
    s.script("\n").unwrap();
    assert!(s.running.is_none());
    assert_eq!(text_of(&s, &b), "a zzwq mark");
}

#[test]
fn typed_spell_takes_the_correction_that_was_typed() {
    let mut s = Session::new();
    let a = put(&mut s, "text", [0, 0], "see zzwq here");
    s.script("SPELL\nsection\n").unwrap();
    assert!(s.running.is_none());
    assert_eq!(text_of(&s, &a), "see section here");
}
