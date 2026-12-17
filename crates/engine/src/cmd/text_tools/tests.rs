use forja_doc::{EntityKind, HAlign, Handle, Text, VAlign};
use forja_geom::Vec2;
use serde_json::{Value, json};

use crate::Session;

const ALL: [&str; 15] = ["L", "C", "R", "A", "M", "F", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"];

fn text_of(s: &Session, h: &str) -> Text {
    let d = s.doc().unwrap();
    match &d.entity(Handle::parse_hex(h).unwrap()).unwrap().kind {
        EntityKind::Text(t) => t.clone(),
        k => panic!("not a TEXT: {}", k.type_name()),
    }
}

fn mtext_of(s: &Session, h: &str) -> forja_doc::MText {
    let d = s.doc().unwrap();
    match &d.entity(Handle::parse_hex(h).unwrap()).unwrap().kind {
        EntityKind::MText(m) => m.clone(),
        k => panic!("not an MTEXT: {}", k.type_name()),
    }
}

fn handle(r: &Value) -> String {
    r["handle"].as_str().unwrap().to_string()
}

/// Where a TEXT is drawn: the bounds the renderer gives it and where its baseline starts.
fn drawn(s: &Session, h: &str) -> (forja_geom::Bounds2, Vec2) {
    let d = s.doc().unwrap();
    let t = text_of(s, h);
    let ts = d.text_style(&t.style).cloned().unwrap_or_default();
    let (_, bb) = forja_render::place_text_entity(d, &t, &t.value);
    let (ha, va) = forja_render::text_align(t.halign, t.valign);
    let p = forja_fonts::TextParams {
        insert: t.insert.xy(),
        align_pt: t.align_pt.map(|p| p.xy()),
        height: t.height,
        rotation: t.rotation,
        width_factor: t.width_factor,
        oblique: t.oblique,
        h: ha,
        v: va,
        backwards: ts.backwards,
        upside_down: ts.upside_down,
    };
    let start = forja_fonts::baseline_start(&forja_render::style_font(&ts), &t.value, &p);
    (bb, start)
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
}

fn same_place(a: &(forja_geom::Bounds2, Vec2), b: &(forja_geom::Bounds2, Vec2), why: &str) {
    assert!(close(a.0.min, b.0.min) && close(a.0.max, b.0.max), "{why}: bounds {:?} became {:?}", a.0, b.0);
    if !why.contains("fit") && !why.contains("align") {
        assert!(close(a.1, b.1), "{why}: baseline start {:?} became {:?}", a.1, b.1);
    }
}

#[test]
fn justifytext_changes_the_justification_without_moving_the_text() {
    for from in ALL {
        for to in ALL {
            let mut s = Session::new();
            let h = handle(&s.execute("text", &json!({"at": [12, 7], "text": "Hello 123", "height": 2.5, "rotation": 30, "justify": from})).unwrap());
            if matches!(from, "A" | "F") {
                // Aligned and fit text need their second point: stretch it a little.
                s.doc_mut()
                    .unwrap()
                    .modify_entity(Handle::parse_hex(&h).unwrap(), |e| {
                        if let EntityKind::Text(t) = &mut e.kind {
                            t.insert = forja_geom::Vec3::new(12.0, 7.0, 0.0);
                            t.align_pt =
                                Some(forja_geom::Vec3::new(12.0 + 20.0 * 30f64.to_radians().cos(), 7.0 + 20.0 * 30f64.to_radians().sin(), 0.0));
                        }
                    })
                    .unwrap();
            }
            let before = drawn(&s, &h);
            s.execute("justifytext", &json!({"handles": [h], "justify": to})).unwrap();
            let after = drawn(&s, &h);
            let why = format!("{from} -> {to}");
            let why = if matches!(from, "A" | "F") || matches!(to, "A" | "F") { format!("{why} (align/fit)") } else { why };
            same_place(&before, &after, &why);
        }
    }
}

#[test]
fn justifytext_stores_the_new_justification_and_anchor() {
    let mut s = Session::new();
    let h = handle(&s.execute("text", &json!({"at": [0, 0], "text": "ABCDEF", "height": 2})).unwrap());
    let start = text_of(&s, &h).insert;
    s.execute("justifytext", &json!({"handles": [h], "justify": "MC"})).unwrap();
    let t = text_of(&s, &h);
    assert_eq!((t.halign, t.valign), (HAlign::Center, VAlign::Middle));
    assert_eq!(t.insert, t.align_pt.unwrap(), "a justified text is stored by its alignment point");
    assert!(t.insert.x > start.x, "the centre lies right of the start: {:?}", t.insert);
    assert!(t.insert.y < start.y + 2.0 && t.insert.y > start.y, "the middle is up by half the height: {:?}", t.insert);
    s.execute("justifytext", &json!({"handles": [h], "justify": "L"})).unwrap();
    let t = text_of(&s, &h);
    assert_eq!((t.halign, t.valign, t.align_pt), (HAlign::Left, VAlign::Baseline, None));
    assert!((t.insert.x - start.x).abs() < 1e-9 && (t.insert.y - start.y).abs() < 1e-9, "back where it started");
}

#[test]
fn justifytext_skips_locked_layers_and_rejects_bad_input() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "LOCK"})).unwrap();
    s.execute("layer.current", &json!({"name": "LOCK"})).unwrap();
    let locked = handle(&s.execute("text", &json!({"at": [0, 0], "text": "A", "height": 1})).unwrap());
    s.execute("layer.current", &json!({"name": "0"})).unwrap();
    let free = handle(&s.execute("text", &json!({"at": [0, 5], "text": "B", "height": 1})).unwrap());
    s.execute("layer.set", &json!({"name": "LOCK", "locked": true})).unwrap();
    let r = s.execute("justifytext", &json!({"handles": [locked, free], "justify": "C"})).unwrap();
    assert_eq!(r["handles"], json!([free]));
    assert_eq!(text_of(&s, &locked).halign, HAlign::Left, "the locked text is untouched");
    assert_eq!(text_of(&s, &free).halign, HAlign::Center);
    for p in [
        json!({"handles": [free], "justify": "sideways"}),
        json!({"handles": [free]}),
        json!({"handles": [], "justify": "C"}),
        json!({"handles": [locked], "justify": "C"}),
        json!({"handles": ["zz"], "justify": "C"}),
        json!({"handles": [free], "justify": 5}),
    ] {
        assert!(s.execute("justifytext", &p).is_err(), "{p}");
    }
    // A single undo step undoes the whole command.
    let steps = s.state().unwrap().undo.len();
    s.execute("justifytext", &json!({"handles": [free], "justify": "R"})).unwrap();
    assert_eq!(s.state().unwrap().undo.len(), steps + 1);
    s.undo().unwrap();
    assert_eq!(text_of(&s, &free).halign, HAlign::Center);
}

#[test]
fn scaletext_keeps_the_existing_justification_point() {
    let mut s = Session::new();
    let h = handle(&s.execute("text", &json!({"at": [10, 4], "text": "Centred", "height": 2, "justify": "MC", "rotation": 20})).unwrap());
    let before = text_of(&s, &h);
    s.execute("scaletext", &json!({"handles": [h], "factor": 3})).unwrap();
    let after = text_of(&s, &h);
    assert!((after.height - 6.0).abs() < 1e-12);
    assert_eq!((after.insert, after.align_pt, after.rotation), (before.insert, before.align_pt, before.rotation));
    assert_eq!(after.value, before.value);
}

#[test]
fn scaletext_scales_about_the_chosen_base_point() {
    for base in ["L", "C", "R", "M", "TL", "TC", "TR", "ML", "MC", "MR", "BL", "BC", "BR"] {
        let mut s = Session::new();
        let h = handle(&s.execute("text", &json!({"at": [10, 4], "text": "Some text", "height": 2, "justify": "C", "rotation": 25})).unwrap());
        // The base point's position on the text, measured by justifying a copy of it there.
        let point_of = |s: &mut Session, h: &str, base: &str| {
            let probe = s.doc().unwrap().entity(Handle::parse_hex(h).unwrap()).unwrap().kind.clone();
            let id = s.add_entity(probe).unwrap();
            let id = id.hex();
            s.execute("justifytext", &json!({"handles": [id], "justify": base})).unwrap();
            let t = text_of(s, &id);
            let p = if (t.halign, t.valign) == (HAlign::Left, VAlign::Baseline) { t.insert.xy() } else { t.align_pt.unwrap().xy() };
            s.execute("erase", &json!({"handles": [id]})).unwrap();
            p
        };
        let before = point_of(&mut s, &h, base);
        s.execute("scaletext", &json!({"handles": [h], "factor": 2.5, "base": base})).unwrap();
        let after = point_of(&mut s, &h, base);
        assert!(close(before, after), "{base}: {before:?} -> {after:?}");
        assert!((text_of(&s, &h).height - 5.0).abs() < 1e-12, "{base}");
    }
}

#[test]
fn scaletext_takes_a_height_or_a_text_to_match() {
    let mut s = Session::new();
    let a = handle(&s.execute("text", &json!({"at": [0, 0], "text": "A", "height": 1})).unwrap());
    let b = handle(&s.execute("text", &json!({"at": [0, 5], "text": "B", "height": 4})).unwrap());
    s.execute("scaletext", &json!({"handles": [a, b], "height": 2.5})).unwrap();
    assert_eq!((text_of(&s, &a).height, text_of(&s, &b).height), (2.5, 2.5), "every text gets the height asked for");
    s.execute("scaletext", &json!({"handles": [a], "match": b})).unwrap();
    assert_eq!(text_of(&s, &a).height, 2.5);
    s.execute("scaletext", &json!({"handles": [a], "height": 7})).unwrap();
    s.execute("scaletext", &json!({"handles": [b], "match": a})).unwrap();
    assert_eq!(text_of(&s, &b).height, 7.0);
}

#[test]
fn scaletext_scales_mtext_and_its_height_codes() {
    let mut s = Session::new();
    let m = handle(
        &s.execute(
            "mtext",
            &json!({"at": [3, 9], "text": "One {\\H4;big} {\\H2x;bigger} \\\\H9;kept\\Ptwo", "height": 2, "width": 30, "justify": "TC"}),
        )
        .unwrap(),
    );
    let before = mtext_of(&s, &m);
    s.execute("scaletext", &json!({"handles": [m], "factor": 2})).unwrap();
    let after = mtext_of(&s, &m);
    assert_eq!((after.height, after.width, after.insert, after.attach), (4.0, 60.0, before.insert, before.attach));
    assert!(after.contents.contains("\\H8;big"), "{}", after.contents);
    assert!(after.contents.contains("\\H2x;"), "relative height codes stay: {}", after.contents);
    assert!(after.contents.contains("\\\\H9;kept"), "an escaped backslash is not a code: {}", after.contents);
}

#[test]
fn scaletext_scales_aligned_and_fit_text_with_their_points() {
    let mut s = Session::new();
    let f = handle(&s.execute("text", &json!({"at": [0, 0], "text": "Fit me", "height": 2, "justify": "F"})).unwrap());
    s.doc_mut()
        .unwrap()
        .modify_entity(Handle::parse_hex(&f).unwrap(), |e| {
            if let EntityKind::Text(t) = &mut e.kind {
                t.align_pt = Some(forja_geom::Vec3::new(20.0, 0.0, 0.0));
            }
        })
        .unwrap();
    s.execute("scaletext", &json!({"handles": [f], "factor": 2})).unwrap();
    let t = text_of(&s, &f);
    assert_eq!((t.halign, t.height), (HAlign::Fit, 4.0));
    assert_eq!((t.insert.x, t.align_pt.unwrap().x), (0.0, 20.0), "a fit text keeps its two points");
    let a = handle(&s.execute("text", &json!({"at": [0, 0], "text": "Align me", "height": 2, "justify": "A"})).unwrap());
    s.doc_mut()
        .unwrap()
        .modify_entity(Handle::parse_hex(&a).unwrap(), |e| {
            if let EntityKind::Text(t) = &mut e.kind {
                t.align_pt = Some(forja_geom::Vec3::new(20.0, 0.0, 0.0));
            }
        })
        .unwrap();
    s.execute("scaletext", &json!({"handles": [a], "factor": 2})).unwrap();
    let t = text_of(&s, &a);
    assert_eq!((t.insert.x, t.align_pt.unwrap().x), (0.0, 40.0), "an aligned text grows from its start");
}

#[test]
fn scaletext_rejects_bad_input_and_leaves_locked_layers() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "LOCK"})).unwrap();
    s.execute("layer.current", &json!({"name": "LOCK"})).unwrap();
    let locked = handle(&s.execute("text", &json!({"at": [0, 0], "text": "A", "height": 1})).unwrap());
    s.execute("layer.current", &json!({"name": "0"})).unwrap();
    let free = handle(&s.execute("text", &json!({"at": [0, 5], "text": "B", "height": 1})).unwrap());
    s.execute("line", &json!({"points": [[0, 0], [1, 1]]})).unwrap();
    let line = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Line(_))).unwrap().handle.hex();
    s.execute("layer.set", &json!({"name": "LOCK", "locked": true})).unwrap();
    let r = s.execute("scaletext", &json!({"handles": [locked, free, line], "factor": 2})).unwrap();
    assert_eq!(r["handles"], json!([free]));
    assert_eq!((text_of(&s, &locked).height, text_of(&s, &free).height), (1.0, 2.0));
    let before = text_of(&s, &free);
    for p in [
        json!({"handles": [free]}),
        json!({"handles": [free], "factor": 0}),
        json!({"handles": [free], "factor": -2}),
        json!({"handles": [free], "factor": "nan"}),
        json!({"handles": [free], "factor": 1e300}),
        json!({"handles": [free], "height": 0}),
        json!({"handles": [free], "height": -1}),
        json!({"handles": [free], "height": 1e300}),
        json!({"handles": [free], "factor": 2, "base": "sideways"}),
        json!({"handles": [free], "match": "zz"}),
        json!({"handles": [free], "match": line}),
        json!({"handles": [], "factor": 2}),
        json!({"handles": [locked], "factor": 2}),
        json!({"handles": [line], "factor": 2}),
        json!({"handles": [free], "factor": 2, "height": 3}),
    ] {
        assert!(s.execute("scaletext", &p).is_err(), "{p}");
    }
    assert_eq!(text_of(&s, &free), before, "a refused command changes nothing");
    let steps = s.state().unwrap().undo.len();
    s.execute("scaletext", &json!({"handles": [free], "factor": 2})).unwrap();
    assert_eq!(s.state().unwrap().undo.len(), steps + 1);
    s.undo().unwrap();
    assert_eq!(text_of(&s, &free), before);
}

#[test]
fn the_command_line_asks_for_the_base_point_and_the_height() {
    let mut s = Session::new();
    let h = handle(&s.execute("text", &json!({"at": [10, 4], "text": "Hello", "height": 2, "justify": "C"})).unwrap());
    let hs = [Handle::parse_hex(&h).unwrap()];
    s.start("scaletext").unwrap();
    assert!(s.prompt_text().contains("Select objects"), "{}", s.prompt_text());
    s.input(crate::Input::Pick(hs.to_vec())).unwrap();
    s.cmdline("").unwrap();
    assert!(
        s.prompt_text().contains("Enter a base point option for scaling [Existing/Left/Center/Middle/Right/TL/TC/TR/ML/MC/MR/BL/BC/BR] <Existing>"),
        "{}",
        s.prompt_text()
    );
    s.cmdline("l").unwrap();
    assert!(s.prompt_text().contains("Specify new height or [Match object/Scale factor] <2>"), "{}", s.prompt_text());
    s.cmdline("5").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(text_of(&s, &h).height, 5.0);

    s.start("scaletext").unwrap();
    s.input(crate::Input::Pick(hs.to_vec())).unwrap();
    s.cmdline("").unwrap();
    s.cmdline("").unwrap();
    s.cmdline("s").unwrap();
    assert!(s.prompt_text().contains("Specify scale factor"), "{}", s.prompt_text());
    s.cmdline("0.5").unwrap();
    assert!(s.running.is_none());
    assert_eq!(text_of(&s, &h).height, 2.5);

    s.start("justifytext").unwrap();
    s.input(crate::Input::Pick(hs.to_vec())).unwrap();
    s.cmdline("").unwrap();
    assert!(
        s.prompt_text().contains("Enter a justification option [Left/Align/Fit/Center/Middle/Right/TL/TC/TR/ML/MC/MR/BL/BC/BR] <Left>"),
        "{}",
        s.prompt_text()
    );
    let before = drawn(&s, &h);
    s.cmdline("br").unwrap();
    assert!(s.running.is_none());
    assert_eq!((text_of(&s, &h).halign, text_of(&s, &h).valign), (HAlign::Right, VAlign::Bottom));
    same_place(&before, &drawn(&s, &h), "justify BR");
}

fn model(s: &Session) -> Vec<(String, EntityKind, forja_color::Color)> {
    s.doc().unwrap().model.iter().map(|e| (e.common.layer.clone(), e.kind.clone(), e.common.color)).collect()
}

fn points_of(k: &EntityKind) -> usize {
    match k {
        EntityKind::Line(_) => 2,
        EntityKind::LwPolyline(p) => p.vertices.len(),
        _ => 0,
    }
}

#[test]
fn txtexp_turns_text_into_the_lines_it_is_drawn_with() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "LET"})).unwrap();
    s.execute("layer.current", &json!({"name": "LET"})).unwrap();
    let h = handle(&s.execute("text", &json!({"at": [3, 4], "text": "Ab 7", "height": 2, "rotation": 20, "justify": "C"})).unwrap());
    let steps = s.state().unwrap().undo.len();
    let t = text_of(&s, &h);
    let (shaped, _) = forja_render::place_text_entity(s.doc().unwrap(), &t, &t.value);
    let want_strokes = shaped.strokes.iter().filter(|st| st.len() >= 2).count();
    let want_loops: usize = shaped.glyphs.iter().flatten().filter(|l| l.len() >= 3).count();
    assert!(want_strokes > 0, "the stroke font draws with strokes");
    let r = s.execute("txtexp", &json!({"handles": [h]})).unwrap();
    let made = model(&s);
    assert_eq!(r["handles"].as_array().unwrap().len(), made.len());
    assert_eq!(made.len(), want_strokes + want_loops);
    assert!(made.iter().all(|(layer, k, _)| layer == "LET" && matches!(k, EntityKind::Line(_) | EntityKind::LwPolyline(_))), "{made:?}");
    // The geometry is the text's own: every point of every stroke is one of the TEXT's.
    let drawn: Vec<Vec2> = shaped.strokes.iter().chain(shaped.glyphs.iter().flatten()).flatten().copied().collect();
    let kept = |p: Vec2| drawn.iter().any(|q| close(*q, p));
    for (_, k, _) in &made {
        let pts: Vec<Vec2> = match k {
            EntityKind::Line(l) => vec![l.a.xy(), l.b.xy()],
            EntityKind::LwPolyline(p) => p.vertices.iter().map(|v| v.p).collect(),
            _ => vec![],
        };
        assert!(pts.iter().all(|p| kept(*p)), "a point not on the text: {pts:?}");
    }
    assert_eq!(made.iter().map(|(_, k, _)| points_of(k)).filter(|n| *n >= 2).count(), made.len());
    assert_eq!(s.state().unwrap().undo.len(), steps + 1, "one undo step");
    s.undo().unwrap();
    assert!(matches!(model(&s).as_slice(), [(_, EntityKind::Text(_), _)]));
}

#[test]
fn txtexp_takes_mtext_with_its_colour_runs_and_leaves_the_rest() {
    let mut s = Session::new();
    let m = handle(&s.execute("mtext", &json!({"at": [0, 10], "text": "red {\\C1;AB} plain\\Pline two", "height": 1.5, "width": 20})).unwrap());
    let line = {
        s.execute("line", &json!({"points": [[0, 0], [5, 5]]})).unwrap();
        s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Line(_))).unwrap().handle.hex()
    };
    let before = {
        let mt = mtext_of(&s, &m);
        forja_render::layout_mtext_entity(s.doc().unwrap(), &mt)
            .pieces
            .iter()
            .map(|p| p.shaped.strokes.len() + p.shaped.glyphs.iter().map(Vec::len).sum::<usize>())
            .sum::<usize>()
    };
    s.execute("txtexp", &json!({"handles": [m, line]})).unwrap();
    let made = model(&s);
    assert!(made.iter().all(|(_, k, _)| matches!(k, EntityKind::Line(_) | EntityKind::LwPolyline(_))), "no MTEXT is left");
    assert!(made.len() >= before.min(1), "geometry made");
    assert!(
        made.iter().any(|(_, _, c)| *c == forja_color::Color::Index(1)),
        "the red run keeps its colour: {:?}",
        made.iter().map(|m| m.2).collect::<Vec<_>>()
    );
    assert!(s.doc().unwrap().entity(Handle::parse_hex(&line).unwrap()).is_some(), "the line is untouched");
}

#[test]
fn txtexp_skips_locked_layers_and_rejects_bad_input() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "LOCK"})).unwrap();
    s.execute("layer.current", &json!({"name": "LOCK"})).unwrap();
    let locked = handle(&s.execute("text", &json!({"at": [0, 0], "text": "A", "height": 1})).unwrap());
    s.execute("layer.set", &json!({"name": "LOCK", "locked": true})).unwrap();
    s.execute("line", &json!({"points": [[0, 0], [5, 5]]})).unwrap();
    let line = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Line(_))).unwrap().handle.hex();
    let n = s.doc().unwrap().model.len();
    for p in [json!({"handles": []}), json!({"handles": [locked]}), json!({"handles": [line]}), json!({"handles": ["zz"]}), json!({"handles": 5})] {
        assert!(s.execute("txtexp", &p).is_err(), "{p}");
    }
    assert_eq!(s.doc().unwrap().model.len(), n);
    // A blank text draws nothing: it stays as it is.
    let blank = handle(&s.execute("text", &json!({"at": [0, 9], "text": " ", "height": 1})).unwrap());
    assert!(s.execute("txtexp", &json!({"handles": [blank]})).is_err());
    assert!(s.doc().unwrap().entity(Handle::parse_hex(&blank).unwrap()).is_some());
}

#[test]
fn txtexp_on_the_command_line() {
    let mut s = Session::new();
    let h = handle(&s.execute("text", &json!({"at": [0, 0], "text": "Hi", "height": 1})).unwrap());
    s.start("txtexp").unwrap();
    assert!(s.prompt_text().contains("Select objects"), "{}", s.prompt_text());
    s.input(crate::Input::Pick(vec![Handle::parse_hex(&h).unwrap()])).unwrap();
    s.cmdline("").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert!(model(&s).iter().all(|(_, k, _)| !matches!(k, EntityKind::Text(_))));
    assert!(!model(&s).is_empty());
}
