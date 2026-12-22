//! PASTESPEC: the clipboard pasted as objects, as a block, as text or as a table.

use forja_engine::doc::EntityKind;
use forja_engine::geom::Vec2;
use forja_engine::{Input, Session};
use serde_json::json;

fn last(s: &Session) -> EntityKind {
    s.doc().unwrap().model.iter().last().unwrap().kind.clone()
}

#[test]
fn text_becomes_an_mtext_that_reads_as_typed() {
    let mut s = Session::new();
    s.execute("pastespec", &json!({ "as": "text", "text": "Note {1}\r\nC:\\Plans", "at": [3, 4] })).unwrap();
    let EntityKind::MText(m) = last(&s) else { panic!("not an MTEXT") };
    assert_eq!(m.contents, "Note \\{1\\}\\PC:\\\\Plans");
    assert!(m.insert.xy().near(Vec2::new(3.0, 4.0), 1e-9));
    s.execute("pastespec", &json!({ "as": "text", "text": "a\tb" })).unwrap();
    assert!(matches!(last(&s), EntityKind::MText(m) if m.contents == "a\tb"), "a tab stays a tab");
}

#[test]
fn cells_become_a_table() {
    let mut s = Session::new();
    s.execute("pastespec", &json!({ "as": "table", "text": "Part\tQty\r\n\"Pipe 2\"\"\"\t4\r\nElbow\t12\r\n", "at": [0, 0] })).unwrap();
    let EntityKind::Table(t) = last(&s) else { panic!("not a table") };
    let rows: Vec<Vec<&str>> = t.cells.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect()).collect();
    assert_eq!(rows, [["Part", "Qty"], ["Pipe 2\"", "4"], ["Elbow", "12"]]);
}

#[test]
fn objects_and_block_follow_the_clipboard() {
    let mut s = Session::new();
    s.start("pastespec").unwrap();
    assert!(s.running.is_none() && s.log.iter().any(|l| l == "Clipboard is empty."), "nothing to paste");
    s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    s.execute("selectall", &json!({})).unwrap();
    s.execute("copybase", &json!({ "base": [0, 0] })).unwrap();
    s.execute("pastespec", &json!({ "as": "objects", "at": [5, 5] })).unwrap();
    assert!(matches!(last(&s), EntityKind::Line(l) if l.a.xy().near(Vec2::new(5.0, 5.0), 1e-9)));
    s.execute("pastespec", &json!({ "as": "block", "at": [1, 1] })).unwrap();
    assert!(matches!(last(&s), EntityKind::Insert(_)));
}

#[test]
fn typed_it_offers_what_the_clipboard_holds() {
    let mut s = Session::new();
    s.clipboard_text = Some("a\tb\nc\td".into());
    let formats = s.execute("pastespec.formats", &json!({})).unwrap();
    assert_eq!(formats["formats"], json!(["table", "text"]));
    s.start("pastespec").unwrap();
    let prompt = s.prompt_text();
    assert!(prompt.contains("Table") && prompt.contains("TExt") && !prompt.contains("Block"), "{prompt}");
    s.cmdline("table").unwrap();
    assert!(!s.preview(Vec2::new(2.0, 2.0)).is_empty(), "the table follows the cursor");
    s.input(Input::Point(Vec2::new(2.0, 2.0))).unwrap();
    assert!(s.running.is_none());
    assert!(matches!(last(&s), EntityKind::Table(t) if t.insert.xy().near(Vec2::new(2.0, 2.0), 1e-9)));
    // Undo takes the whole paste back.
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 0);
    // Plain words are no table, and neither is code indented with tabs.
    s.clipboard_text = Some("if x {\n\treturn\n}\n".into());
    assert_eq!(s.execute("pastespec.formats", &json!({})).unwrap()["formats"], json!(["text"]));
    s.clipboard_text = Some("just words".into());
    assert_eq!(s.execute("pastespec.formats", &json!({})).unwrap()["formats"], json!(["text"]));
    assert!(s.execute("pastespec", &json!({ "as": "objects" })).is_err());
}

#[test]
fn hostile_text_is_bounded() {
    let mut s = Session::new();
    for p in [
        json!({ "as": "text", "text": "" }),
        json!({ "as": "text", "text": " \n " }),
        json!({ "as": "picture", "text": "x" }),
        json!({ "as": 3 }),
        json!({ "as": "text", "text": "x".repeat(20_000_000) }),
    ] {
        assert!(s.execute("pastespec", &p).is_err());
    }
    let wide = vec!["x"; 100_000].join("\t");
    let _ = s.execute("pastespec", &json!({ "as": "table", "text": wide }));
    let tall = "x\ty\n".repeat(200_000);
    let _ = s.execute("pastespec", &json!({ "as": "table", "text": tall }));
    s.execute("pastespec", &json!({ "as": "text", "text": "a\u{0}\u{7}b", "at": [0, 0] })).unwrap();
    assert!(matches!(last(&s), EntityKind::MText(m) if m.contents == "ab"));
}
