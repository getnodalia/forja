//! PLOTSTAMP and -PLOTSTAMP: the settings, what PLOT hands the plotter with them, and the stamp
//! in PREVIEW.

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, base64_decode, set_io};
use serde_json::{Value, json};

/// A plotter that echoes the stamp it was given.
fn fake_plot(_: &forja_doc::Drawing, _: &forja_doc::Space, opts: &Value) -> Result<Vec<u8>, String> {
    Ok(opts.get("stamp").cloned().unwrap_or(Value::Null).to_string().into_bytes())
}

fn session() -> Session {
    set_io(IoHooks { read: |_, _| Err("no reader in this test".into()), write: |_, _| Err("no writer in this test".into()), plot: Some(fake_plot) });
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[0, 0], [100, 0]]})).unwrap();
    s
}

/// The stamp the plotter was given and the reply's `stamped`.
fn told(s: &mut Session, params: Value) -> (Value, bool) {
    let r = s.execute("plot", &params).unwrap();
    let v = serde_json::from_slice(&base64_decode(r["data"].as_str().unwrap()).unwrap()).unwrap();
    (v, r["stamped"].as_bool().unwrap())
}

#[test]
fn settings_are_read_and_changed_all_or_nothing() {
    let mut s = session();
    let r = s.execute("plotstamp", &json!({})).unwrap();
    assert_eq!((&r["on"], &r["loginName"], &r["location"]), (&json!(false), &json!(false), &json!("bottomLeft")));
    let r = s
        .execute("plotstamp", &json!({"on": true, "user1": "Rev B", "location": "TR", "offset": [1, 0.5], "height": 0.1, "units": "inches"}))
        .unwrap();
    assert_eq!((&r["user1"], &r["location"], &r["offset"]), (&json!("Rev B"), &json!("topRight"), &json!([25.4, 12.7])));
    assert!((r["height"].as_f64().unwrap() - 2.54).abs() < 1e-9);
    let kept = s.settings.plot_stamp.clone();
    for bad in [
        json!({"user1": "x", "height": 0}),
        json!({"user1": "x", "height": 1e9}),
        json!({"user1": "x", "offset": [1]}),
        json!({"user1": "x", "offset": [1, 1e9]}),
        json!({"user1": "x", "location": "middle"}),
        json!({"user1": "x", "on": 1}),
        json!({"user1": 5}),
        json!({"user1": "x".repeat(251)}),
        json!({"user1": "x", "units": "pixels"}),
        json!({"user1": "x", "colour": "red"}),
    ] {
        assert!(s.execute("plotstamp", &bad).is_err(), "{bad}");
        assert_eq!(s.settings.plot_stamp, kept, "{bad}");
    }
    let r = s.execute("plotstamp", &json!({"reset": true, "plotScale": true})).unwrap();
    assert_eq!((&r["on"], &r["user1"], &r["plotScale"]), (&json!(false), &json!(""), &json!(true)));
}

#[test]
fn a_plot_is_stamped_when_the_setting_or_the_plot_says_so() {
    let mut s = session();
    assert_eq!(told(&mut s, json!({})), (Value::Null, false));
    let (v, stamped) = told(&mut s, json!({"stamp": true, "device": "Forja PDF", "paper": "A3"}));
    assert!(stamped);
    assert_eq!(v["facts"]["device"], json!("Forja PDF"));
    assert_eq!(v["facts"]["paper"], json!("ISO A3 (297.00 x 420.00 MM)"));
    assert!(!v["facts"]["drawing"].as_str().unwrap().is_empty());
    let date = v["facts"]["dateTime"].as_str().unwrap();
    assert!(date.len() == 16 && date.starts_with("20"), "{date}");
    s.execute("plotstamp", &json!({"on": true, "user1": "Rev B"})).unwrap();
    let (v, stamped) = told(&mut s, json!({}));
    assert_eq!((&v["stamp"]["user1"], stamped), (&json!("Rev B"), true));
    assert_eq!(told(&mut s, json!({"stamp": false})), (Value::Null, false));
    assert!(s.execute("plot", &json!({"stamp": "yes"})).is_err());
    // A model-space SVG has no sheet: the setting leaves it out, asking for it reaches the plotter.
    assert_eq!(told(&mut s, json!({"output": "svg"})), (Value::Null, false));
    assert!(told(&mut s, json!({"output": "svg", "stamp": true})).1);
    assert!(told(&mut s, json!({"output": "svg", "layout": "Layout1"})).1);
    // PUBLISH plots each sheet, so each one is stamped.
    let r = s.execute("publish", &json!({})).unwrap();
    let sheets = r["sheets"].as_array().unwrap();
    assert!(sheets.len() > 1 && sheets.iter().all(|sheet| sheet["stamped"] == json!(true)), "{sheets:?}");
}

#[test]
fn the_stamp_names_the_file_without_its_folder() {
    let mut s = session();
    s.state_mut().unwrap().path = Some("/home/someone/projects/plan.dwg".into());
    let (v, _) = told(&mut s, json!({"stamp": true}));
    assert_eq!(v["facts"]["drawing"], json!("plan.dwg"));
}

fn message(s: &Session) -> String {
    s.current_prompt().map(|p| p.message).unwrap_or_default()
}

fn typed(s: &mut Session, answers: &[&str]) {
    for a in answers {
        s.cmdline(a).unwrap_or_else(|e| panic!("{a:?}: {e}"));
    }
}

#[test]
fn the_typed_form_asks_option_by_option_until_enter() {
    let mut s = session();
    typed(&mut s, &["-plotstamp", "ON"]);
    assert!(s.settings.plot_stamp.on, "at once");
    // Fields: drawing no, layout kept, date no, login yes, the rest kept.
    typed(&mut s, &["F", "N", "", "N", "Y", "", "", ""]);
    let st = s.settings.plot_stamp.clone();
    assert_eq!((st.drawing_name, st.layout_name, st.date_time, st.login_name, st.plot_scale), (false, true, false, true, false));
    typed(&mut s, &["U", "Rev B", ""]);
    assert_eq!(s.settings.plot_stamp.user1, "Rev B");
    typed(&mut s, &["U", ".", "Checked"]);
    assert_eq!((s.settings.plot_stamp.user1.as_str(), s.settings.plot_stamp.user2.as_str()), ("", "Checked"));
    typed(&mut s, &["LO", "TR", "V", "Y", "3,4", "B"]);
    let st = s.settings.plot_stamp.clone();
    assert_eq!((st.location.as_str(), st.vertical, st.upside_down, st.offset, st.from_paper_border), ("topRight", true, true, [3.0, 4.0], true));
    typed(&mut s, &["UN", "I", "T", "", "0.2", "N"]);
    let st = s.settings.plot_stamp.clone();
    assert!((st.height - 5.08).abs() < 1e-9 && !st.single_line && st.font == "Forja Stroke", "{st:?}");
    assert!(s.running.is_some());
    typed(&mut s, &[""]);
    assert!(!s.running.is_some(), "Enter leaves");
}

#[test]
fn a_refused_answer_asks_again_and_esc_drops_the_open_option() {
    let mut s = session();
    typed(&mut s, &["-plotstamp", "LO", "TR", "", ""]);
    let ask = message(&s);
    assert!(ask.contains("offset"), "{ask}");
    for wrong in ["3", "1,2,3", "a,b", "1,99999"] {
        let _ = s.cmdline(wrong);
        assert_eq!(message(&s), ask, "{wrong}");
    }
    s.cancel();
    assert_eq!(s.settings.plot_stamp, forja_doc::PlotStamp::default(), "the corner answered before Esc is dropped");
}

/// Dark pixels of PREVIEW's bottom left corner (a tenth of the sheet's height).
fn ink(s: &mut Session, params: Value) -> usize {
    let r = s.execute("preview", &params).unwrap();
    let png = base64_decode(r["data"].as_str().unwrap()).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let top = pm.height() * 9 / 10;
    (top..pm.height()).flat_map(|y| (0..pm.width()).map(move |x| (x, y))).filter(|(x, y)| pm.pixel(*x, *y).unwrap().red() < 128).count()
}

#[test]
fn preview_shows_the_stamp() {
    let mut s = session();
    assert_eq!(ink(&mut s, json!({})), 0);
    assert!(ink(&mut s, json!({"stamp": true})) > 50);
    s.execute("plotstamp", &json!({"on": true})).unwrap();
    assert!(ink(&mut s, json!({})) > 50);
    assert_eq!(ink(&mut s, json!({"stamp": false})), 0);
    assert!(ink(&mut s, json!({"layout": "Layout1"})) > 50);
}
