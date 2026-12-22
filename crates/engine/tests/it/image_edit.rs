//! IMAGECLIP, IMAGEADJUST, IMAGEFRAME, IMAGEQUALITY, TRANSPARENCY and CLIP.

use std::sync::Arc;

use forja_engine::doc::{Common, EntityKind, Handle, Image, Insert, Raster, Space};
use forja_engine::geom::{Vec2, Vec3};
use forja_engine::render::{self, Kind, Options};
use forja_engine::{Input, Session};
use serde_json::{Value, json};

/// An image of 10 x 4 pixels, 10 drawing units to a pixel, with its corner at `at`.
fn image(s: &mut Session, at: (f64, f64), turned: bool) -> String {
    let (u, v) = if turned { (Vec3::new(8.0, 6.0, 0.0), Vec3::new(-6.0, 8.0, 0.0)) } else { (Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 10.0, 0.0)) };
    let i =
        Image { insert: Vec3::new(at.0, at.1, 0.0), u, v, size: Vec2::new(10.0, 4.0), path: "a.png".into(), name: "a".into(), ..Image::default() };
    let d = s.doc_mut().unwrap();
    d.rasters.insert("a.png", Arc::new(Raster::new(10, 4, vec![200; 160]).unwrap()));
    d.add(&Space::Model, Common::default(), EntityKind::Image(i)).unwrap().hex()
}

fn line(s: &mut Session) -> String {
    let r = s.execute("line", &json!({ "points": [[0, 0], [100, 0]] })).unwrap();
    r["handles"][0].as_str().unwrap().to_string()
}

fn get(s: &Session, hex: &str) -> Image {
    match &s.doc().unwrap().entity(Handle::parse_hex(hex).unwrap()).unwrap().kind {
        EntityKind::Image(i) => i.clone(),
        k => panic!("{k:?}"),
    }
}

fn pick(hex: &str) -> Input {
    Input::Pick(vec![Handle::parse_hex(hex).unwrap()])
}

/// Start `cmd` with nothing selected and select `hex`.
fn typed(s: &mut Session, cmd: &str, hex: &str) {
    s.set_selection(Vec::new());
    s.cmdline(cmd).unwrap();
    s.input(pick(hex)).unwrap();
    s.input(Input::Enter).unwrap();
}

/// No command is waiting for an answer.
fn idle(s: &Session) -> bool {
    s.prompt_text() == "Command:"
}

fn near(a: &[Vec2], b: &[[f64; 2]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p.x - q[0]).abs() < 1e-9 && (p.y - q[1]).abs() < 1e-9)
}

#[test]
fn a_rectangle_is_kept_in_pixels_and_can_be_turned_off_on_and_deleted() {
    let mut s = Session::new();
    let a = image(&mut s, (100.0, 200.0), false);
    let b = image(&mut s, (500.0, 0.0), false);
    let r = s.execute("imageclip", &json!({ "handle": a, "rectangle": [[150, 230], [120, 210]] })).unwrap();
    assert_eq!(r, json!({ "handles": [a], "option": "new" }));
    // Pixel coordinates count from the centre of the top left pixel.
    let i = get(&s, &a);
    assert!(i.clipping && !i.clip_inverted && near(&i.clip, &[[1.5, 0.5], [4.5, 2.5]]), "{:?}", i.clip);
    assert!(!get(&s, &b).clipping, "the other image stays whole");
    // The query gives the boundary in drawing coordinates.
    let q = s.execute("imageclip", &json!({ "handle": a })).unwrap();
    assert_eq!(
        q["clips"][0],
        json!({ "handle": a, "boundary": [[120.0, 230.0], [150.0, 230.0], [150.0, 210.0], [120.0, 210.0]], "enabled": true, "inverted": false })
    );
    s.execute("imageclip", &json!({ "handle": a, "option": "off" })).unwrap();
    assert!(!get(&s, &a).clipping && get(&s, &a).clip.len() == 2, "off keeps the boundary");
    s.execute("imageclip", &json!({ "handle": a, "option": "on" })).unwrap();
    assert!(get(&s, &a).clipping);
    s.execute("imageclip", &json!({ "handle": a, "option": "delete" })).unwrap();
    assert!(!get(&s, &a).clipping && get(&s, &a).clip.is_empty());
    assert_eq!(s.execute("imageclip", &json!({ "handle": a })).unwrap()["clips"][0]["boundary"], Value::Null);
    s.execute("undo", &json!({})).unwrap();
    assert!(get(&s, &a).clipping, "one undo step");
}

#[test]
fn polygons_polylines_and_turned_images() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    s.execute("imageclip", &json!({ "handle": a, "points": [[10, 10], [60, 10], [30, 30]], "invert": true })).unwrap();
    let i = get(&s, &a);
    assert!(i.clip_inverted && near(&i.clip, &[[0.5, 2.5], [5.5, 2.5], [2.5, 0.5], [0.5, 2.5]]), "kept closed: {:?}", i.clip);
    let q = s.execute("imageclip", &json!({ "handle": a, "option": "query" })).unwrap();
    assert_eq!((q["clips"][0]["boundary"].as_array().unwrap().len(), &q["clips"][0]["inverted"]), (3, &json!(true)));
    // A new boundary starts from scratch: not inverted.
    let pl = s.execute("pline", &json!({ "points": [[0, 0], [40, 0], [40, 20], [0, 20]], "closed": true })).unwrap();
    s.execute("imageclip", &json!({ "handle": a, "polyline": pl["handle"] })).unwrap();
    let i = get(&s, &a);
    assert!(!i.clip_inverted && i.clip.len() == 5, "{:?}", i.clip);
    // On a turned image the sides of the rectangle keep to the drawing's axes: a polygon in pixels.
    let t = image(&mut s, (0.0, 0.0), true);
    s.execute("imageclip", &json!({ "handle": t, "rectangle": [[10, 20], [30, 40]] })).unwrap();
    let i = get(&s, &t);
    assert_eq!(i.clip.len(), 5);
    let back = i.clip_outline().unwrap();
    assert!(
        back.iter().all(|p| [10.0, 30.0].iter().any(|x| (p.x - x).abs() < 1e-9) && [20.0, 40.0].iter().any(|y| (p.y - y).abs() < 1e-9)),
        "{back:?}"
    );
}

#[test]
fn refused_boundaries_change_nothing() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let far = image(&mut s, (5000.0, 0.0), false);
    let l = line(&mut s);
    for p in [
        json!({ "handle": l, "rectangle": [[0, 0], [10, 10]] }),
        json!({ "handles": [a, far], "rectangle": [[0, 0], [10, 10]] }),
        json!({ "handle": a, "rectangle": [[0, 0], [0, 10]] }),
        json!({ "handle": a, "points": [[0, 0], [10, 10]] }),
        json!({ "handle": a, "points": [[0, 0], [10, 10], [20, 20]] }),
        json!({ "handle": a, "polyline": l }),
        json!({ "handle": a, "option": "on" }),
        json!({ "handle": a, "option": "new" }),
        json!({ "handle": a, "option": "sideways" }),
        json!({}),
    ] {
        assert!(s.execute("imageclip", &p).is_err(), "{p}");
    }
    assert!(get(&s, &a).clip.is_empty() && !get(&s, &a).clipping && !get(&s, &far).clipping);
    // An image of no size has no pixels to place the boundary on.
    let zero = image(&mut s, (0.0, 0.0), false);
    s.doc_mut()
        .unwrap()
        .modify_entity(Handle::parse_hex(&zero).unwrap(), |e| {
            if let EntityKind::Image(i) = &mut e.kind {
                i.u = Vec3::ZERO
            }
        })
        .unwrap();
    assert!(s.execute("imageclip", &json!({ "handle": zero, "rectangle": [[0, 0], [10, 10]] })).is_err());
}

#[test]
fn a_file_s_own_full_boundary_is_not_a_clip() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let full = vec![Vec2::new(-0.5, -0.5), Vec2::new(9.5, 3.5)];
    s.doc_mut()
        .unwrap()
        .modify_entity(Handle::parse_hex(&a).unwrap(), |e| {
            if let EntityKind::Image(i) = &mut e.kind {
                i.clip = full
            }
        })
        .unwrap();
    assert_eq!(s.execute("imageclip", &json!({ "handle": a })).unwrap()["clips"][0]["boundary"], Value::Null);
    assert!(s.execute("imageclip", &json!({ "handle": a, "option": "on" })).is_err());
}

#[test]
fn typed_imageclip_follows_the_prompts() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    typed(&mut s, "icl", &a);
    assert!(s.prompt_text().contains("Enter image clipping option or [ON/OFF/Delete/New boundary]"), "{}", s.prompt_text());
    // XCLIP's own options are not offered here.
    s.cmdline("p").unwrap();
    assert!(s.prompt_text().contains("Enter image clipping option"), "{}", s.prompt_text());
    for t in ["n", "i", "r", "10,10", "40,30"] {
        s.cmdline(t).unwrap();
    }
    let i = get(&s, &a);
    assert!(i.clipping && i.clip_inverted && near(&i.clip, &[[0.5, 0.5], [3.5, 2.5]]), "{i:?}");
    // The clipped image asks before the old boundary goes; No leaves it.
    typed(&mut s, "imageclip", &a);
    s.cmdline("n").unwrap();
    assert!(s.prompt_text().contains("Delete old boundary"), "{}", s.prompt_text());
    s.cmdline("n").unwrap();
    assert!(idle(&s) && get(&s, &a).clip_inverted);
    typed(&mut s, "imageclip", &a);
    s.cmdline("d").unwrap();
    assert!(get(&s, &a).clip.is_empty());
    // Nothing but lines selected.
    let l = line(&mut s);
    typed(&mut s, "imageclip", &l);
    assert!(idle(&s) && s.log.iter().any(|l| l.contains("No raster images selected.")), "{:?}", s.log);
}

#[test]
fn clip_takes_an_image_or_a_reference() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let l = line(&mut s);
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [l], "keep": "delete" })).unwrap();
    let kind = EntityKind::Insert(Insert { block: "B".into(), scale: Vec3::new(1.0, 1.0, 1.0), ..Insert::default() });
    let r = s.doc_mut().unwrap().add(&Space::Model, Common::default(), kind).unwrap().hex();
    let reference_clipped = |s: &Session| match &s.doc().unwrap().entity(Handle::parse_hex(&r).unwrap()).unwrap().kind {
        EntityKind::Insert(i) => i.clip.is_some(),
        _ => false,
    };
    s.execute("clip", &json!({ "handle": r, "rectangle": [[20, -10], [70, 10]] })).unwrap();
    assert!(reference_clipped(&s) && !get(&s, &a).clipping);
    s.execute("clip", &json!({ "handle": a, "rectangle": [[20, 10], [70, 20]] })).unwrap();
    assert!(get(&s, &a).clipping);
    // Typed: the prompt follows what was picked.
    typed(&mut s, "clip", &a);
    assert!(s.prompt_text().contains("Enter image clipping option"), "{}", s.prompt_text());
    s.cmdline("d").unwrap();
    assert!(!get(&s, &a).clipping);
    typed(&mut s, "clip", &r);
    assert!(s.prompt_text().contains("Clipdepth"), "{}", s.prompt_text());
    s.cmdline("d").unwrap();
    assert!(!reference_clipped(&s));
    let l = line(&mut s);
    assert!(s.execute("clip", &json!({ "handle": l, "option": "off" })).is_err());
    typed(&mut s, "clip", &l);
    assert!(idle(&s) && s.log.iter().any(|t| t.contains("VPCLIP")), "{:?}", s.log);
}

#[test]
fn adjust_sets_what_it_is_given_and_reports_the_rest() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let b = image(&mut s, (500.0, 0.0), false);
    let r = s.execute("imageadjust", &json!({ "handles": [a, b], "brightness": 70, "fade": "25" })).unwrap();
    assert_eq!(r["images"][1], json!({ "handle": b, "brightness": 70, "contrast": 50, "fade": 25 }));
    let i = get(&s, &a);
    assert_eq!((i.brightness, i.contrast, i.fade), (70, 50, 25));
    for p in [json!({ "handle": a, "contrast": 101 }), json!({ "handle": a, "brightness": 10, "fade": -1 }), json!({ "handle": a, "fade": "much" })] {
        assert!(s.execute("imageadjust", &p).is_err(), "{p}");
    }
    assert_eq!(get(&s, &a).brightness, 70, "a refused call changes nothing");
    // The drawing shows it.
    let list = render::build(s.doc().unwrap(), &Space::Model, &Options::default());
    assert!(list.images.iter().all(|i| i.pixels().rgba()[0] > 200), "brighter than the file");
}

#[test]
fn typed_imageadjust_offers_the_image_s_own_values() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let b = image(&mut s, (500.0, 0.0), false);
    s.execute("imageadjust", &json!({ "handle": a, "contrast": 33 })).unwrap();
    typed(&mut s, "iad", &a);
    assert!(s.prompt_text().contains("Enter image option or [Contrast/Fade/Brightness] <Brightness>"), "{}", s.prompt_text());
    s.cmdline("z").unwrap();
    s.cmdline("c").unwrap();
    assert!(s.prompt_text().contains("Enter contrast value (0-100) <33>"), "{}", s.prompt_text());
    s.cmdline("300").unwrap();
    assert!(s.log.iter().any(|l| l.contains("Requires a value between 0 and 100.")) && !idle(&s));
    s.cmdline("80").unwrap();
    assert_eq!(get(&s, &a).contrast, 80);
    // Enter takes the default option and keeps the value; several images start from the usual ones.
    typed(&mut s, "iad", &a);
    s.input(Input::Enter).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(idle(&s) && get(&s, &a).brightness == 50);
    s.cmdline("iad").unwrap();
    s.input(Input::Pick([&a, &b].iter().map(|h| Handle::parse_hex(h).unwrap()).collect())).unwrap();
    s.input(Input::Enter).unwrap();
    s.cmdline("c").unwrap();
    assert!(s.prompt_text().contains("<50>"), "{}", s.prompt_text());
    s.input(Input::Cancel).unwrap();
    assert_eq!(get(&s, &a).contrast, 80);
}

#[test]
fn transparency_turns_the_see_through_pixels_on_and_off() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let on = |s: &Session| get(s, &a).display & Image::TRANSPARENT != 0;
    assert!(!on(&s));
    s.execute("transparency", &json!({ "handle": a, "on": true })).unwrap();
    assert!(on(&s) && get(&s, &a).display & 7 == Image::default().display & 7, "the other flags stay");
    assert!(s.execute("transparency", &json!({ "handle": a })).is_err());
    typed(&mut s, "transparency", &a);
    assert!(s.prompt_text().contains("Enter transparency mode or [ON/OFF] <ON>"), "{}", s.prompt_text());
    s.cmdline("maybe").unwrap();
    s.cmdline("off").unwrap();
    assert!(!on(&s) && idle(&s));
}

#[test]
fn frame_and_quality_are_settings_of_the_drawing() {
    let mut s = Session::new();
    image(&mut s, (0.0, 0.0), false);
    let frame = |s: &Session, plot: bool| {
        let d = s.doc().unwrap();
        let l = if plot { render::build_plot(d, &Space::Model, &Options::default()) } else { render::build(d, &Space::Model, &Options::default()) };
        l.prims.iter().any(|p| p.kind == Kind::Polyline)
    };
    assert_eq!(s.execute("imageframe", &json!({})).unwrap()["IMAGEFRAME"], 1);
    assert!(frame(&s, false) && frame(&s, true));
    s.execute("imageframe", &json!({ "value": 2 })).unwrap();
    assert!(frame(&s, false) && !frame(&s, true));
    s.cmdline("imageframe").unwrap();
    assert!(s.prompt_text().contains("Enter new value for IMAGEFRAME or [0/1/2] <2>"), "{}", s.prompt_text());
    s.cmdline("5").unwrap();
    s.cmdline("0").unwrap();
    assert!(!frame(&s, false) && !frame(&s, true));
    assert!(s.execute("imageframe", &json!({ "value": 3 })).is_err());
    assert_eq!(s.execute("getvar", &json!({ "name": "IMAGEFRAME" })).unwrap()["value"], 0);

    let smooth = |s: &Session| render::build(s.doc().unwrap(), &Space::Model, &Options::default()).images[0].smooth;
    assert_eq!(s.execute("imagequality", &json!({})).unwrap()["quality"], "high");
    assert!(smooth(&s));
    s.cmdline("imagequality").unwrap();
    assert!(s.prompt_text().contains("Enter image quality setting or [High/Draft] <High>"), "{}", s.prompt_text());
    s.cmdline("best").unwrap();
    s.cmdline("d").unwrap();
    assert_eq!(s.execute("imagequality", &json!({})).unwrap()["quality"], "draft");
    assert!(!smooth(&s));
    assert!(s.execute("imagequality", &json!({ "quality": 5 })).is_err());
}

#[test]
fn an_attached_image_with_see_through_pixels_is_transparent() {
    forja_engine::cmd::file::set_image_decoder(|b| Raster::new(2, 1, vec![9, 9, 9, 255, 9, 9, 9, b[0]]).ok_or_else(|| "no".into()));
    let mut s = Session::new();
    let mut attached = |alpha: u8| {
        let data = forja_engine::cmd::file::base64_encode(&[alpha]);
        let r = s.execute("imageattach", &json!({ "path": format!("i{alpha}.png"), "data": data })).unwrap();
        get(&s, r["handle"].as_str().unwrap()).display & Image::TRANSPARENT != 0
    };
    assert!(attached(0) && !attached(255));
}

#[test]
fn an_images_own_properties_are_set_like_other_properties() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), false);
    let b = image(&mut s, (200.0, 0.0), false);
    let l = line(&mut s);
    s.execute("imageclip", &json!({ "handle": a, "rectangle": [[10, 10], [50, 30]] })).unwrap();
    let all = json!({ "handles": [a, b, l], "brightness": 60, "contrast": "40", "fade": 25, "showClipped": false, "backgroundTransparency": true });
    assert_eq!(s.execute("properties.set", &all).unwrap()["changed"], 3);
    for h in [&a, &b] {
        let i = get(&s, h);
        assert_eq!((i.brightness, i.contrast, i.fade, i.clipping, i.display), (60, 40, 25, false, 15));
    }
    // Shown clipped again, only the one that has a boundary is.
    s.execute("properties.set", &json!({ "handles": [a, b], "showClipped": true, "showImage": false, "backgroundTransparency": false })).unwrap();
    assert_eq!((get(&s, &a).clipping, get(&s, &b).clipping, get(&s, &a).display), (true, false, 6));
    // A value out of range changes nothing, the other settings included.
    for bad in [json!(101), json!(-1), json!("dark")] {
        assert!(s.execute("properties.set", &json!({ "handles": [a], "contrast": 10, "fade": bad })).is_err());
    }
    assert_eq!(get(&s, &a).contrast, 40);
}

#[test]
fn hostile_params_never_panic() {
    let mut s = Session::new();
    let a = image(&mut s, (0.0, 0.0), true);
    let values = [json!(null), json!(-1), json!(1e308), json!("x"), json!([]), json!([[1e308, -1e308], [-1e308, 1e308]]), json!({}), json!(true)];
    for cmd in ["imageclip", "imageadjust", "imagequality", "transparency", "imageframe", "clip"] {
        for key in ["handles", "option", "rectangle", "points", "polyline", "invert", "brightness", "fade", "quality", "on", "value"] {
            for v in &values {
                let _ = s.execute(cmd, &json!({ "handle": a, key: v }));
            }
        }
    }
    render::build(s.doc().unwrap(), &Space::Model, &Options::default());
}
