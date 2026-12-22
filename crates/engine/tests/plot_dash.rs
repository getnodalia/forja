//! The typed forms -PLOT, -PAGESETUP, -VIEW and -LAYOUT.

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, set_io};
use serde_json::{Value, json};

#[path = "support/temp_dir.rs"]
mod temp_dir;

use temp_dir::TempDir;

/// A plotter that writes the options it was given.
fn fake_plot(_: &forja_doc::Drawing, _: &forja_doc::Space, opts: &Value) -> Result<Vec<u8>, String> {
    Ok(opts.to_string().into_bytes())
}

fn session() -> Session {
    set_io(IoHooks { read: |_, _| Err("no reader in this test".into()), write: |_, _| Err("no writer in this test".into()), plot: Some(fake_plot) });
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[0, 0], [100, 50]]})).unwrap();
    s
}

/// Type each answer in turn.
fn type_in(s: &mut Session, answers: &[&str]) {
    for a in answers {
        s.cmdline(a).unwrap();
    }
}

fn prompt(s: &Session) -> String {
    s.current_prompt().map(|p| p.display()).unwrap_or_default()
}

/// The answer is refused: the same question is asked again.
fn rejected(s: &mut Session, answer: &str) {
    let before = prompt(s);
    s.cmdline(answer).unwrap();
    assert_eq!(prompt(s), before, "`{answer}` was accepted");
}

fn told(path: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn the_dash_names_of_view_and_layout_ask_the_typed_questions() {
    let mut s = session();
    s.cmdline("-view").unwrap();
    assert!(prompt(&s).contains("[?/Delete/"), "{}", prompt(&s));
    s.cancel();
    s.cmdline("-layout").unwrap();
    assert!(prompt(&s).starts_with("Enter layout option [Copy/Delete/New/"), "{}", prompt(&s));
}

#[test]
fn pagesetup_is_set_at_the_command_line() {
    let mut s = session();
    s.execute("layout.set", &json!({"name": "Layout1"})).unwrap();
    s.cmdline("-pagesetup").unwrap();
    assert!(prompt(&s).starts_with("Enter an output device name or [?]"), "{}", prompt(&s));
    type_in(&mut s, &["", "A3"]);
    // A question that offers its answers is written without "or".
    assert!(prompt(&s).starts_with("Enter drawing orientation [Portrait/Landscape]"), "{}", prompt(&s));
    type_in(&mut s, &["Portrait", "1:2", "10,5", "Yes", "monochrome.ctb", "No"]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    let p = s.doc().unwrap().layout("Layout1").unwrap().page.clone();
    assert_eq!((p.width_mm, p.height_mm, p.landscape), (297.0, 420.0, false));
    assert_eq!((p.scale, p.scale_to_fit, p.lineweights), (0.5, false, false));
    assert_eq!(p.plot_style_table, "monochrome.ctb");
    // The offset is typed in paper units: inches in a new (imperial) drawing.
    let unit = forja_render::paper::page_unit_mm(s.doc().unwrap(), &p);
    assert_eq!(p.offset_mm, [10.0 * unit, 5.0 * unit]);
    s.execute("u", &json!({})).unwrap();
    assert_eq!(s.doc().unwrap().layout("Layout1").unwrap().page.scale, 1.0, "one undo step");
}

#[test]
fn pagesetup_keeps_what_enter_leaves_and_asks_again_after_a_wrong_answer() {
    let mut s = session();
    s.execute("layout.set", &json!({"name": "Layout1"})).unwrap();
    let before = s.doc().unwrap().layout("Layout1").unwrap().page.clone();
    s.cmdline("-pagesetup").unwrap();
    rejected(&mut s, "No Such Plotter");
    type_in(&mut s, &[""]);
    rejected(&mut s, "A-none");
    type_in(&mut s, &["", ""]);
    rejected(&mut s, "0");
    type_in(&mut s, &["", "", "No", ""]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    let after = s.doc().unwrap().layout("Layout1").unwrap().page.clone();
    assert_eq!((after.paper.clone(), after.scale, after.offset_mm), (before.paper.clone(), before.scale, before.offset_mm));
    assert_eq!(after.plot_style_table, "None", "No to plot styles");
}

#[test]
fn pagesetup_is_refused_in_the_model_tab() {
    let mut s = session();
    assert!(s.cmdline("-pagesetup").is_err());
    assert!(s.current_prompt().is_none());
}

#[test]
fn a_plot_typed_without_detail_takes_the_layouts_page_setup() {
    let dir = TempDir::new("plotdash");
    let out = dir.join("sheet.pdf");
    let mut s = session();
    s.execute("layout.set", &json!({"name": "Layout1"})).unwrap();
    s.cmdline("-plot").unwrap();
    assert!(prompt(&s).starts_with("Detailed plot configuration? [Yes/No] <No>"), "{}", prompt(&s));
    type_in(&mut s, &["", "", "", out.to_str().unwrap(), "", ""]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    let v = told(&out);
    assert_eq!(v["layout"], json!("Layout1"));
    assert_eq!(v["deviceName"], json!("Forja PDF"));
    assert!(v.get("width").is_none() && v.get("scale").is_none(), "{v}");
}

#[test]
fn a_plot_that_is_not_proceeded_with_writes_nothing() {
    let dir = TempDir::new("plotdash");
    let out = dir.join("sheet.pdf");
    let mut s = session();
    s.cmdline("-plot").unwrap();
    type_in(&mut s, &["", "", "", out.to_str().unwrap(), "No"]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    assert!(!out.exists());
}

#[test]
fn a_detailed_model_plot_sends_every_answer_to_the_plotter() {
    let dir = TempDir::new("plotdash");
    let out = dir.join("model.pdf");
    let mut s = session();
    s.cmdline("-plot").unwrap();
    type_in(&mut s, &["Yes", "Model", "", "A3", "Landscape", "Window", "0,0", "100,60", "1:4", "2,3", "Yes", "monochrome.ctb", "No"]);
    type_in(&mut s, &[out.to_str().unwrap(), "Yes"]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    let v = told(&out);
    assert_eq!(v["layout"], json!("Model"));
    assert_eq!(v["paperName"], json!("ISO A3 (297.00 x 420.00 MM)"));
    assert_eq!((&v["width"], &v["height"]), (&json!(297.0), &json!(420.0)));
    assert_eq!(v["landscape"], json!(true));
    assert_eq!(v["window"], json!([[0.0, 0.0], [100.0, 60.0]]));
    assert_eq!((&v["scale"], &v["fit"]), (&json!(0.25), &json!(false)));
    assert_eq!(v["center"], json!(false));
    assert_eq!(v["offset"], json!([2.0 * 25.4, 3.0 * 25.4]), "inches to millimetres");
    assert_eq!(v["plotStyleTable"], json!("monochrome.ctb"));
    assert_eq!(v["lineweights"], json!(false));
}

#[test]
fn a_detailed_layout_plot_can_save_its_settings_to_the_layout() {
    let dir = TempDir::new("plotdash");
    let out = dir.join("layout.pdf");
    let mut s = session();
    s.cmdline("-plot").unwrap();
    // A layout is plotted whole, at its page setup's offset: no area and offset questions.
    type_in(&mut s, &["Yes", "Layout1", "", "A3", "Landscape", "Fit", "No", "Yes", out.to_str().unwrap(), "Yes", ""]);
    assert!(s.current_prompt().is_none(), "{}", prompt(&s));
    let v = told(&out);
    assert_eq!((&v["layout"], &v["fit"], &v["plotStyleTable"]), (&json!("Layout1"), &json!(true), &json!("None")));
    let p = &s.doc().unwrap().layout("Layout1").unwrap().page;
    assert_eq!((p.width_mm, p.landscape, p.scale_to_fit, p.plot_style_table.as_str()), (297.0, true, true, "None"));
}
