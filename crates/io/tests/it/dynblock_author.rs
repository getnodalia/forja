//! Dynamic blocks made in Forja: `dynblock::author` writes the objects the Block Editor makes, a
//! save as DXF and as DWG keeps them, and references then behave as the same block's in AutoCAD.
//!
//! The numbers marked "AutoCAD" were read from references AutoCAD itself had changed; the blocks
//! here are made with the same parameters and objects.

use forja_doc::dynblock::author::*;
use forja_doc::dynblock::*;
use forja_doc::geom::{Vec2, Vec3};
use forja_doc::{Block, Circle, Common, Drawing, Entity, EntityKind, Handle, Insert, Line, Space};
use forja_io::{read, write};

const TAU: f64 = std::f64::consts::TAU;

fn v(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

/// A drawing with an empty block B.
fn drawing() -> Drawing {
    let mut d = Drawing::default();
    d.blocks.insert("B".into(), std::sync::Arc::new(Block::new("B")));
    d
}

fn draw(d: &mut Drawing, kind: EntityKind) -> Handle {
    let handle = d.new_handle();
    let mut b = (**d.block("B").unwrap()).clone();
    b.entities.push(Entity { handle, common: Common::default(), kind });
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    handle
}

fn line(d: &mut Drawing, a: Vec3, b: Vec3) -> Handle {
    draw(d, EntityKind::Line(Line { a, b }))
}

fn circle(d: &mut Drawing, center: Vec3, radius: f64) -> Handle {
    draw(d, EntityKind::Circle(Circle { center, radius }))
}

fn insert(d: &mut Drawing) -> Handle {
    let i = Insert { block: "B".into(), insert: v(100.0, 0.0), scale: Vec3::new(1.0, 1.0, 1.0), ..Default::default() };
    d.add(&Space::Model, Common::default(), EntityKind::Insert(i)).unwrap()
}

fn param(d: &mut Drawing, kind: ParameterKind, grips: usize) -> i32 {
    add_parameter(d, "B", &NewParameter { kind, label_at: None, grips }).unwrap()
}

fn act(d: &mut Drawing, kind: ActionKind, parameter: i32, point: GripPart, selection: &[Handle]) -> i32 {
    add_action(d, "B", &NewAction { kind, parameter, point, selection: selection.to_vec(), at: None }).unwrap()
}

fn linear(base: Vec3, end: Vec3) -> ParameterKind {
    ParameterKind::Linear { base, end, label: String::new(), description: String::new(), values: ValueSet::default(), from_midpoint: false }
}

fn xy(base: Vec3, end: Vec3) -> ParameterKind {
    let none = String::new;
    ParameterKind::Xy { base, end, x_label: none(), y_label: none(), x_values: ValueSet::default(), y_values: ValueSet::default() }
}

fn rotation(base: Vec3, end: Vec3, zero: Vec3) -> ParameterKind {
    ParameterKind::Rotation { base, end, zero, label: String::new(), description: String::new(), values: ValueSet::default() }
}

fn visibility() -> ParameterKind {
    ParameterKind::Visibility { at: v(0.0, 9.0), label: String::new(), description: String::new(), controlled: Vec::new(), states: Vec::new() }
}

fn lookup() -> ParameterKind {
    ParameterKind::Lookup { at: v(0.0, -9.0), label: String::new(), description: String::new() }
}

fn moves() -> ActionKind {
    ActionKind::Move { multiplier: 1.0, angle_offset: 0.0 }
}

fn stretch(a: Vec2, b: Vec2) -> ActionKind {
    ActionKind::Stretch { frame: vec![a, b], vertices: Vec::new(), multiplier: 1.0, angle_offset: 0.0 }
}

/// `d` finished as BSAVE does, and what a DXF and a DWG save of it read back as.
fn saved(mut d: Drawing) -> [Drawing; 3] {
    finish(&mut d, "B");
    let of = |name: &str| read(&write(&d, name).unwrap(), name).unwrap();
    [of("a.dxf"), of("a.dwg"), d.clone()]
}

/// The geometry reference `h` shows, to a millionth.
fn shown(d: &Drawing, h: Handle) -> Vec<Vec<f64>> {
    let EntityKind::Insert(i) = &d.entity(h).unwrap().kind else { panic!("not a reference") };
    let round = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
    let mut out: Vec<Vec<f64>> = d
        .block(&i.block)
        .unwrap()
        .entities
        .iter()
        .filter(|e| e.common.visible)
        .map(|e| match &e.kind {
            EntityKind::Line(l) => vec![round(l.a.x), round(l.a.y), round(l.b.x), round(l.b.y)],
            EntityKind::Circle(c) => vec![round(c.center.x), round(c.center.y), round(c.radius)],
            k => panic!("{}", k.type_name()),
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

fn set(d: &mut Drawing, h: Handle, name: &str, value: &str) {
    set_property(d, h, name, value).unwrap_or_else(|e| panic!("{name}={value}: {e}"));
}

fn values(d: &Drawing, h: Handle) -> Vec<(String, String)> {
    custom_properties(d, h).unwrap().1.into_iter().map(|p| (p.name, p.value)).collect()
}

fn reference_in(d: &Drawing) -> Handle {
    d.model.iter().find(|e| matches!(e.kind, EntityKind::Insert(_))).unwrap().handle
}

fn near(a: &[Vec<f64>], b: &[&[f64]], within: f64) {
    assert!(
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().zip(*y).all(|(p, q)| (p - q).abs() <= within)),
        "{a:?} vs {b:?}"
    );
}

#[test]
fn a_made_stretch_follows_its_distance() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(10.0, 0.0));
    let c = circle(&mut d, v(10.0, 5.0), 1.0);
    let still = circle(&mut d, v(0.0, 5.0), 1.0);
    let p = param(&mut d, linear(v(0.0, -3.0), v(10.0, -3.0)), 2);
    act(&mut d, stretch(Vec2::new(8.0, -5.0), Vec2::new(12.0, 8.0)), p, GripPart::End, &[l, c]);
    let _ = still;
    insert(&mut d);
    for mut d in saved(d) {
        let m = dynamic_block(&d, "B").unwrap();
        let ActionKind::Stretch { vertices, .. } = &m.actions[0].kind else { panic!() };
        assert_eq!(vertices.iter().map(|v| v.1.clone()).collect::<Vec<_>>(), [vec![1], vec![0]]);
        assert!(m.other.iter().all(|k| k.ends_with("GRIP") || k == "BLOCKGRIPLOCATIONCOMPONENT"), "{:?}", m.other);
        let r = reference_in(&d);
        assert_eq!(values(&d, r), [("Distance1".to_string(), "10.0000".to_string())]);
        set(&mut d, r, "Distance1", "14");
        near(&shown(&d, r), &[&[0.0, 0.0, 14.0, 0.0], &[0.0, 5.0, 1.0], &[14.0, 5.0, 1.0]], 1e-9);
        let grips = grips(&d, r);
        // No action follows the base point, so the reference has no grip there.
        assert_eq!(grips.iter().map(|g| (g.part, g.at)).collect::<Vec<_>>(), [(GripPart::End, Vec2::new(114.0, -3.0))]);
    }
}

#[test]
fn a_made_rotation_turns_as_autocads() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(0.0, 7.5));
    let p = param(&mut d, rotation(v(0.0, 0.0), v(0.0, 5.0), v(5.0, 0.0)), 1);
    act(&mut d, ActionKind::Rotate { own_base: false }, p, GripPart::At, &[l]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        // AutoCAD.
        for (angle, x, y) in [("50", 4.8209, 5.7453), ("0", 7.5, 0.0), ("225", -5.3033, -5.3033)] {
            set(&mut d, r, "Angle1", angle);
            near(&shown(&d, r), &[&[0.0, 0.0, x, y]], 1e-4);
        }
    }
}

#[test]
fn a_rotation_turns_about_its_own_base_point() {
    let mut d = drawing();
    let l = line(&mut d, v(10.0, 2.0), v(20.0, 2.0));
    let p = param(&mut d, rotation(v(10.0, 2.0), v(15.0, 2.0), v(15.0, 2.0)), 1);
    act(&mut d, ActionKind::Rotate { own_base: false }, p, GripPart::At, &[l]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        set(&mut d, r, "Angle1", "90");
        near(&shown(&d, r), &[&[10.0, 2.0, 10.0, 12.0]], 1e-9);
    }
}

#[test]
fn a_made_flip_mirrors_as_autocads() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, -5.0), v(5.0, 0.0));
    let kind = ParameterKind::Flip {
        base: v(0.0, 0.0),
        end: v(0.0, 7.602752046755313),
        label: String::new(),
        description: String::new(),
        states: Default::default(),
    };
    let p = param(&mut d, kind, 1);
    act(&mut d, ActionKind::Flip, p, GripPart::At, &[l]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        assert_eq!(values(&d, r), [("Flip state1".to_string(), "Not flipped".to_string())]);
        set(&mut d, r, "Flip state1", "Flipped");
        near(&shown(&d, r), &[&[0.0, -5.0, -5.0, 0.0]], 1e-9);
        set(&mut d, r, "Flip state1", "Not flipped");
        near(&shown(&d, r), &[&[0.0, -5.0, 5.0, 0.0]], 1e-9);
    }
}

#[test]
fn a_made_scale_scales_as_autocads() {
    let mut d = drawing();
    let c = circle(&mut d, v(0.0, 0.0), 5.0);
    let p = param(&mut d, linear(v(0.0, 0.0), v(5.0, 0.0)), 2);
    act(&mut d, ActionKind::Scale { own_base: false }, p, GripPart::At, &[c]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        set(&mut d, r, "Distance1", "7.5");
        near(&shown(&d, r), &[&[0.0, 0.0, 7.5]], 1e-9); // AutoCAD.
    }
}

#[test]
fn a_made_array_repeats_as_autocads() {
    let mut d = drawing();
    let c = circle(&mut d, v(0.0, 0.0), 5.0);
    let p = param(&mut d, xy(v(0.0, 5.0), v(5.0, 0.0)), 4);
    act(&mut d, ActionKind::Array { row_offset: 20.0, column_offset: 25.0 }, p, GripPart::At, &[c]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        // The reference is at 100,0.
        drag_grip(&mut d, r, p, GripPart::Base, Vec2::new(100.0, 104.303888075734)).unwrap();
        drag_grip(&mut d, r, p, GripPart::End, Vec2::new(200.59269849759175, 0.0)).unwrap();
        let got = shown(&d, r);
        assert_eq!(got.len(), 20); // AutoCAD, as are the places below.
        for (i, x) in [0.0, 25.0, 50.0, 75.0].into_iter().enumerate() {
            for (j, y) in [19.3039, 39.3039, 59.3039, 79.3039, 99.3039].into_iter().enumerate() {
                near(&got[i * 5 + j..=i * 5 + j], &[&[x, y, 5.0]], 1e-4);
            }
        }
    }
}

#[test]
fn a_moved_point_and_a_polar_distance_move_objects() {
    let mut d = drawing();
    let (a, b) = (circle(&mut d, v(3.0, 0.0), 1.0), circle(&mut d, v(0.0, 0.0), 2.0));
    let p = param(&mut d, ParameterKind::Point { at: v(3.0, 0.0), label: String::new(), description: String::new() }, 1);
    act(&mut d, moves(), p, GripPart::At, &[a]);
    let none = String::new;
    let polar = ParameterKind::Polar {
        base: v(0.0, 0.0),
        end: v(4.0, 0.0),
        label: none(),
        description: none(),
        values: ValueSet::default(),
        angle_label: none(),
        angles: ValueSet::default(),
    };
    let q = param(&mut d, polar, 2);
    act(&mut d, ActionKind::Move { multiplier: 0.5, angle_offset: 0.0 }, q, GripPart::End, &[b]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        set(&mut d, r, "Position1 X", "8");
        set(&mut d, r, "Distance1", "10");
        near(&shown(&d, r), &[&[3.0, 0.0, 2.0], &[8.0, 0.0, 1.0]], 1e-9);
    }
}

#[test]
fn made_visibility_states_show_their_objects() {
    let mut d = drawing();
    let (a, b) = (circle(&mut d, v(0.0, 0.0), 1.0), circle(&mut d, v(9.0, 0.0), 2.0));
    let p = param(&mut d, visibility(), 1);
    add_state(&mut d, "B", "Small", NewState::Like("VisibilityState0")).unwrap();
    set_visible(&mut d, "B", Some(&["Small".into()]), &[b], false).unwrap();
    add_state(&mut d, "B", "None", NewState::HideAll).unwrap();
    add_state(&mut d, "B", "All", NewState::ShowAll).unwrap();
    rename_state(&mut d, "B", "visibilitystate0", "Both").unwrap();
    // What is drawn while Small is current is only in Small.
    let c = circle(&mut d, v(5.0, 5.0), 3.0);
    appear(&mut d, "B", "Small", &[c]).unwrap();
    order_states(&mut d, "B", &["Small".into(), "Both".into(), "All".into(), "None".into()]).unwrap();
    let ParameterKind::Visibility { controlled, states, .. } = &dynamic_block(&d, "B").unwrap().parameters[0].kind else { panic!() };
    assert_eq!(controlled, &[a, b, c]);
    assert_eq!(states.iter().map(|s| s.visible.clone()).collect::<Vec<_>>(), [vec![a, c], vec![a, b], vec![a, b], vec![]]);
    let _ = p;
    finish(&mut d, "B");
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        // A new reference shows the first state.
        near(&shown(&d, r), &[&[0.0, 0.0, 1.0], &[5.0, 5.0, 3.0]], 1e-9);
        assert_eq!(values(&d, r), [("Visibility1".to_string(), "Small".to_string())]);
        set(&mut d, r, "Visibility1", "Both");
        near(&shown(&d, r), &[&[0.0, 0.0, 1.0], &[9.0, 0.0, 2.0]], 1e-9);
        set(&mut d, r, "Visibility1", "None");
        assert!(shown(&d, r).is_empty());
    }
}

/// A line with a distance, two visibility states and a lookup table of both.
fn with_lookup() -> (Drawing, [i32; 3]) {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(10.0, 0.0));
    circle(&mut d, v(0.0, 0.0), 1.0);
    let p = param(&mut d, linear(v(0.0, 0.0), v(10.0, 0.0)), 1);
    act(&mut d, stretch(Vec2::new(8.0, -5.0), Vec2::new(12.0, 8.0)), p, GripPart::End, &[l]);
    let q = param(&mut d, visibility(), 1);
    add_state(&mut d, "B", "Bare", NewState::HideAll).unwrap();
    set_visible(&mut d, "B", Some(&["Bare".into()]), &[l], true).unwrap();
    let k = param(&mut d, lookup(), 1);
    let col = |node, property: &str| LookupColumn { node, property: property.into(), lookup: false, unmatched: String::new() };
    let row = |a: &str, b: &str, c: &str| vec![a.to_string(), b.to_string(), c.to_string()];
    // The lookup's own column can come first: it is stored last.
    set_lookup(&mut d, "B", k, &[col(k, ""), col(p, ""), col(q, "")], &[row("Long", "20", "Bare"), row("Short", "10", "VisibilityState0")]).unwrap();
    (d, [p, q, k])
}

#[test]
fn a_made_lookup_table_sets_its_values() {
    let (mut d, [p, q, k]) = with_lookup();
    let m = dynamic_block(&d, "B").unwrap();
    let ActionKind::Lookup { columns, rows } = &m.actions[1].kind else { panic!("{:?}", m.actions) };
    assert_eq!(
        columns.iter().map(|c| (c.node, c.property.as_str(), c.lookup, c.unmatched.as_str())).collect::<Vec<_>>(),
        [(p, "UpdatedDistance", false, "Custom"), (q, "VisibilityState", false, "Custom"), (k, "lookupString", true, "Custom"),]
    );
    assert_eq!(rows[0], ["20", "Bare", "Long"]);
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        set(&mut d, r, "Lookup1", "Long");
        near(&shown(&d, r), &[&[0.0, 0.0, 20.0, 0.0]], 1e-9);
        assert_eq!(values(&d, r)[1].1, "Bare");
        set(&mut d, r, "Distance1", "10");
        set(&mut d, r, "Visibility1", "VisibilityState0");
        assert_eq!(values(&d, r)[2].1, "Short");
    }
}

#[test]
fn a_renamed_state_is_renamed_in_lookup_tables_and_a_used_one_stays() {
    let (mut d, _) = with_lookup();
    rename_state(&mut d, "B", "Bare", "Naked").unwrap();
    let ActionKind::Lookup { rows, .. } = &dynamic_block(&d, "B").unwrap().actions[1].kind.clone() else { panic!() };
    assert_eq!(rows[0], ["20", "Naked", "Long"]);
    assert!(remove_state(&mut d, "B", "Naked").unwrap_err().contains("lookup"));
}

/// Every object of the block's graph is one of its nodes and the other way round, and what
/// they name exists.
fn consistent(d: &Drawing) {
    let kinds: Vec<&str> = d.foreign.objects.iter().map(|o| o.kind.as_str()).collect();
    let graph = d.foreign.objects.iter().find(|o| o.kind == "ACAD_EVALUATION_GRAPH").unwrap();
    let nodes: Vec<Handle> = graph.tags.iter().filter(|t| t.code == 360).filter_map(|t| Handle::parse_hex(&t.value)).collect();
    let mut parts: Vec<Handle> = d.foreign.objects.iter().filter(|o| o.kind.starts_with("BLOCK")).map(|o| o.handle).collect();
    let mut sorted = nodes.clone();
    sorted.sort_unstable();
    parts.sort_unstable();
    assert_eq!(sorted, parts, "{kinds:?}");
    let ids: Vec<i32> = graph.tags.iter().filter(|t| t.code == 95).filter_map(|t| t.value.trim().parse().ok()).collect();
    for p in dynamic_block(d, "B").unwrap().parameters {
        assert!(p.grips.iter().all(|g| *g == 0 || ids.contains(g)));
    }
}

#[test]
fn removing_a_parameter_takes_its_grips_actions_and_columns() {
    let (mut d, [p, q, k]) = with_lookup();
    consistent(&d);
    remove(&mut d, "B", p).unwrap();
    consistent(&d);
    let m = dynamic_block(&d, "B").unwrap();
    assert_eq!(m.parameters.iter().map(|p| p.node).collect::<Vec<_>>(), [q, k]);
    let ActionKind::Lookup { columns, rows } = &m.actions[0].kind else { panic!() };
    assert_eq!((columns.len(), rows[0].clone(), m.actions.len()), (2, vec!["Bare".to_string(), "Long".to_string()], 1));
    // The visibility states no longer list what went.
    let ParameterKind::Visibility { states, .. } = &m.parameters[0].kind else { panic!() };
    let alive: Vec<Handle> = d.foreign.objects.iter().map(|o| o.handle).collect();
    assert!(states.iter().all(|s| s.active.iter().all(|h| alive.contains(h))));
    remove(&mut d, "B", k).unwrap();
    consistent(&d);
    assert!(dynamic_block(&d, "B").unwrap().actions.is_empty(), "the table goes with its last lookup parameter");
    assert!(remove(&mut d, "B", 999).is_err());
}

#[test]
fn erased_objects_leave_the_lists() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(10.0, 0.0));
    let c = circle(&mut d, v(10.0, 0.0), 1.0);
    let p = param(&mut d, linear(v(0.0, 0.0), v(10.0, 0.0)), 2);
    act(&mut d, stretch(Vec2::new(8.0, -5.0), Vec2::new(12.0, 8.0)), p, GripPart::End, &[l, c]);
    param(&mut d, visibility(), 1);
    let mut b = (**d.block("B").unwrap()).clone();
    b.entities.remove(l);
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    for d in saved(d) {
        let m = dynamic_block(&d, "B").unwrap();
        assert_eq!(m.actions[0].selection, [c]);
        let ActionKind::Stretch { vertices, .. } = &m.actions[0].kind else { panic!() };
        assert_eq!(vertices, &[(c, vec![0])]);
        let ParameterKind::Visibility { controlled, states, .. } = &m.parameters[1].kind else { panic!() };
        assert_eq!((controlled.clone(), states[0].visible.clone()), (vec![c], vec![c]));
    }
}

#[test]
fn grips_can_be_changed_and_put_in_order() {
    let mut d = drawing();
    circle(&mut d, v(0.0, 0.0), 1.0);
    let p = param(&mut d, xy(v(0.0, 0.0), v(6.0, 4.0)), 4);
    let at = |d: &Drawing| block_grips(d, "B").iter().map(|g| (g.part, g.at.x, g.at.y)).collect::<Vec<_>>();
    assert_eq!(at(&d), [(GripPart::End, 6.0, 4.0), (GripPart::Base, 0.0, 0.0), (GripPart::BaseXEndY, 0.0, 4.0), (GripPart::EndXBaseY, 6.0, 0.0)]);
    let ids: Vec<i32> = block_grips(&d, "B").iter().map(|g| g.node).collect();
    set_cycle(&mut d, "B", &[ids[2], ids[0]]).unwrap();
    assert_eq!(
        block_grips(&d, "B").iter().map(|g| (g.cycles, g.order)).collect::<Vec<_>>(),
        [(true, Some(1)), (false, None), (true, Some(0)), (false, None)]
    );
    assert!(set_cycle(&mut d, "B", &[ids[0], ids[0]]).is_err() && set_cycle(&mut d, "B", &[p]).is_err());
    // Its grips follow its points.
    change_parameter(&mut d, "B", p, &ParameterChange { kind: Some(xy(v(1.0, 0.0), v(6.0, 5.0))), ..Default::default() }).unwrap();
    assert_eq!(at(&d)[..3], [(GripPart::End, 6.0, 5.0), (GripPart::Base, 1.0, 0.0), (GripPart::BaseXEndY, 1.0, 5.0)]);
    for n in [1, 0, 2, 4] {
        change_parameter(&mut d, "B", p, &ParameterChange { grips: Some(n), ..Default::default() }).unwrap();
        assert_eq!(block_grips(&d, "B").len(), n);
        consistent(&d);
    }
    assert!(change_parameter(&mut d, "B", p, &ParameterChange { grips: Some(3), ..Default::default() }).is_err());
}

#[test]
fn a_changed_action_keeps_its_place_in_the_graph() {
    let mut d = drawing();
    let (a, b) = (circle(&mut d, v(0.0, 0.0), 1.0), circle(&mut d, v(4.0, 0.0), 1.0));
    let p = param(&mut d, linear(v(0.0, 0.0), v(4.0, 0.0)), 2);
    let m = act(&mut d, moves(), p, GripPart::End, &[b]);
    let change = ActionChange {
        kind: Some(ActionKind::Move { multiplier: 2.0, angle_offset: 0.0 }),
        selection: Some(vec![a, b]),
        element: Some("Slide".into()),
        ..Default::default()
    };
    change_action(&mut d, "B", m, &change).unwrap();
    insert(&mut d);
    for mut d in saved(d) {
        let r = reference_in(&d);
        assert_eq!(dynamic_block(&d, "B").unwrap().actions[0].name, "Slide");
        set(&mut d, r, "Distance1", "5");
        near(&shown(&d, r), &[&[2.0, 0.0, 1.0], &[6.0, 0.0, 1.0]], 1e-9);
    }
}

#[test]
fn a_copied_block_has_its_own_parameters() {
    let (mut d, [p, ..]) = with_lookup();
    let b = Block { name: "C".into(), ..(**d.block("B").unwrap()).clone() };
    d.blocks.insert("C".into(), std::sync::Arc::new(b));
    copy_dynamic(&mut d, "B", "C").unwrap();
    // A second copy takes the first's place, and changing one doesn't change the other.
    let count = d.foreign.objects.len();
    copy_dynamic(&mut d, "B", "C").unwrap();
    assert_eq!(d.foreign.objects.len(), count);
    remove(&mut d, "B", p).unwrap();
    assert_eq!(dynamic_block(&d, "C").unwrap().parameters.len(), 3);
    assert_eq!(dynamic_block(&d, "B").unwrap().parameters.len(), 2);
    for d in saved(d) {
        let m = dynamic_block(&d, "C").unwrap();
        assert_eq!((m.parameters.len(), m.actions.len()), (3, 2));
        assert_eq!(m.actions[0].selection.len(), 1);
        // Each block's action works on its own objects.
        for name in ["B", "C"] {
            for h in dynamic_block(&d, name).unwrap().actions.iter().flat_map(|a| &a.selection) {
                assert!(d.block(name).unwrap().entities.get(*h).is_some(), "{name} {h:?}");
            }
        }
    }
}

#[test]
fn saved_dynamic_copies_have_distinct_entities_and_local_targets() {
    let (mut d, _) = with_lookup();
    for name in ["A", "C"] {
        let b = Block { name: name.into(), ..(**d.block("B").unwrap()).clone() };
        d.blocks.insert(name.into(), std::sync::Arc::new(b));
        copy_dynamic(&mut d, "B", name).unwrap();
    }
    let original = d.block("B").unwrap().entities.handles();
    for file in ["copies.dxf", "copies.dwg"] {
        let saved = read(&write(&d, file).unwrap(), file).unwrap();
        let mut seen = std::collections::HashSet::new();
        for name in ["A", "B", "C"] {
            let b = saved.block(name).unwrap();
            assert_eq!(b.entities.len(), 2, "{file} {name}");
            assert!(b.entities.iter().all(|e| seen.insert(e.handle)), "{file} {name}");
            let m = dynamic_block(&saved, name).unwrap();
            let stretch = m.actions.iter().find(|a| matches!(a.kind, ActionKind::Stretch { .. })).unwrap();
            let line = b.entities.iter().find(|e| matches!(e.kind, EntityKind::Line(_))).unwrap().handle;
            assert_eq!(stretch.selection, [line], "{file} {name}");
            let ActionKind::Stretch { vertices, .. } = &stretch.kind else { panic!() };
            assert_eq!(vertices[0].0, line, "{file} {name}");
            let ParameterKind::Visibility { controlled, states, .. } = &m.parameters[1].kind else { panic!() };
            assert_eq!(controlled.len(), 2);
            assert!(controlled.iter().all(|h| b.entities.contains(*h)), "{file} {name}");
            assert_eq!(states.iter().find(|s| s.name == "Bare").unwrap().visible, [line], "{file} {name}");
            assert_eq!(d.block(name).unwrap().entities.handles(), original);
        }
    }
}

#[test]
fn references_follow_a_block_that_changed() {
    let (mut d, [p, ..]) = with_lookup();
    finish(&mut d, "B");
    let (r, plain) = (insert(&mut d), insert(&mut d));
    set(&mut d, r, "Distance1", "20");
    let long: &[&[f64]] = &[&[0.0, 0.0, 1.0], &[0.0, 0.0, 20.0, 0.0]];
    near(&shown(&d, r), long, 1e-9);
    // A line more, which the same action stretches.
    let l = line(&mut d, v(0.0, 4.0), v(10.0, 4.0));
    let m = dynamic_block(&d, "B").unwrap();
    let a = m.actions.iter().find(|a| matches!(a.kind, ActionKind::Stretch { .. })).unwrap();
    let selection = [a.selection.clone(), vec![l]].concat();
    change_action(&mut d, "B", a.node, &ActionChange { selection: Some(selection), ..Default::default() }).unwrap();
    finish(&mut d, "B");
    near(&shown(&d, r), long, 1e-9);
    refresh(&mut d, "B");
    let blocks: Vec<String> = d.blocks.keys().cloned().collect();
    refresh(&mut d, "B");
    // It keeps the name of the block it shows, and nothing is left behind.
    assert_eq!(d.blocks.keys().cloned().collect::<Vec<_>>(), blocks);
    let more: &[&[f64]] = &[&[0.0, 0.0, 1.0], &[0.0, 0.0, 20.0, 0.0], &[0.0, 4.0, 20.0, 4.0]];
    for mut d in saved(d) {
        near(&shown(&d, r_of(&d, r)), more, 1e-9);
        let r = r_of(&d, r);
        assert_eq!(values(&d, r).iter().find(|x| x.0 == "Distance1").unwrap().1, "20.0000");
        // And it can still be changed.
        set(&mut d, r, "Distance1", "12");
        near(&shown(&d, r), &[&[0.0, 0.0, 1.0], &[0.0, 0.0, 12.0, 0.0], &[0.0, 4.0, 12.0, 4.0]], 1e-9);
    }
    let _ = (p, plain);
}

/// The reference that was the first drawn, in a drawing read back.
fn r_of(d: &Drawing, was: Handle) -> Handle {
    d.model.iter().map(|e| e.handle).find(|h| *h == was).unwrap_or_else(|| reference_in(d))
}

#[test]
fn a_reference_whose_state_is_gone_shows_the_first() {
    let mut d = drawing();
    let (a, b) = (circle(&mut d, v(0.0, 0.0), 1.0), circle(&mut d, v(9.0, 0.0), 2.0));
    let q = param(&mut d, visibility(), 1);
    add_state(&mut d, "B", "Other", NewState::Like("VisibilityState0")).unwrap();
    set_visible(&mut d, "B", Some(&["Other".into()]), &[a], false).unwrap();
    finish(&mut d, "B");
    let r = insert(&mut d);
    set(&mut d, r, "Visibility1", "Other");
    near(&shown(&d, r), &[&[9.0, 0.0, 2.0]], 1e-9);
    remove_state(&mut d, "B", "Other").unwrap();
    finish(&mut d, "B");
    refresh(&mut d, "B");
    near(&shown(&d, r), &[&[0.0, 0.0, 1.0], &[9.0, 0.0, 2.0]], 1e-9);
    assert_eq!(values(&d, r), [("Visibility1".to_string(), "VisibilityState0".to_string())]);
    // With no parameters left, the reference is an ordinary one that shows the block.
    remove(&mut d, "B", q).unwrap();
    refresh(&mut d, "B");
    let EntityKind::Insert(i) = &d.entity(r).unwrap().kind else { panic!() };
    assert_eq!(i.block, "B");
    assert!(d.foreign.objects.iter().all(|o| o.kind == "DICTIONARY" && o.tags.iter().all(|t| t.code != 360)), "{:?}", d.foreign.objects);
    let _ = b;
}

#[test]
fn saved_parameters_can_be_put_back() {
    let (mut d, [p, ..]) = with_lookup();
    let before = d.clone();
    remove(&mut d, "B", p).unwrap();
    param(&mut d, linear(v(0.0, 0.0), v(3.0, 3.0)), 1);
    restore_dynamic(&mut d, &before, "B");
    assert_eq!(dynamic_block(&d, "B"), dynamic_block(&before, "B"));
    assert_eq!(d.foreign.objects.len(), before.foreign.objects.len());
    // A block that had none loses what it was given.
    let mut d = drawing();
    let before = d.clone();
    param(&mut d, linear(v(0.0, 0.0), v(3.0, 3.0)), 1);
    restore_dynamic(&mut d, &before, "B");
    assert_eq!(dynamic_block(&d, "B"), None);
    assert!(d.foreign.objects.iter().all(|o| o.kind == "DICTIONARY"), "{:?}", d.foreign.objects);
}

#[test]
fn value_sets_are_kept() {
    let mut d = drawing();
    circle(&mut d, v(0.0, 0.0), 1.0);
    let set = |flags, minimum, maximum, increment, list: &[f64]| ValueSet { flags, minimum, maximum, increment, list: list.to_vec() };
    let list = ParameterKind::Linear {
        base: v(0.0, 0.0),
        end: v(4.0, 0.0),
        label: "Width".into(),
        description: "How wide".into(),
        values: set(8, 0.0, 0.0, 0.0, &[2.0, 4.0, 6.0]),
        from_midpoint: true,
    };
    let turn = ParameterKind::Rotation {
        base: v(0.0, 0.0),
        end: v(4.0, 0.0),
        zero: v(4.0, 0.0),
        label: "Turn".into(),
        description: String::new(),
        values: set(7, 0.0, TAU / 2.0, TAU / 8.0, &[]),
    };
    param(&mut d, list.clone(), 1);
    param(&mut d, turn.clone(), 1);
    for d in saved(d) {
        let m = dynamic_block(&d, "B").unwrap();
        assert_eq!([m.parameters[0].kind.clone(), m.parameters[1].kind.clone()], [list.clone(), turn.clone()]);
    }
}

#[test]
fn what_makes_no_sense_is_refused_and_changes_nothing() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(10.0, 0.0));
    let p = param(&mut d, linear(v(0.0, 0.0), v(10.0, 0.0)), 2);
    let k = param(&mut d, lookup(), 1);
    param(&mut d, visibility(), 1);
    let before = d.clone();
    let new = |kind: ParameterKind, grips| NewParameter { kind, label_at: None, grips };
    let nan = f64::NAN;
    let named = |label: &str| ParameterKind::Point { at: v(0.0, 0.0), label: label.into(), description: String::new() };
    for bad in [
        new(linear(v(0.0, 0.0), v(0.0, 0.0)), 2),
        new(linear(v(nan, 0.0), v(1.0, 0.0)), 2),
        new(linear(v(0.0, 0.0), v(f64::INFINITY, 0.0)), 2),
        new(linear(v(0.0, 0.0), v(1.0, 0.0)), 7),
        new(xy(v(0.0, 0.0), v(1.0, 1.0)), 3),
        new(visibility(), 1),
        new(named("DISTANCE1"), 1),
        new(named("two\nlines"), 1),
        new(ParameterKind::Alignment { base: v(0.0, 0.0), end: v(1.0, 0.0) }, 1),
        new(ParameterKind::Other { dxf_type: "X".into() }, 1),
    ] {
        assert!(add_parameter(&mut d, "B", &bad).is_err(), "{bad:?}");
    }
    assert!(add_parameter(&mut d, "NOPE", &new(linear(v(0.0, 0.0), v(1.0, 0.0)), 2)).is_err());
    let action = |kind, parameter, point, selection: &[Handle]| NewAction { kind, parameter, point, selection: selection.to_vec(), at: None };
    for bad in [
        action(moves(), 99, GripPart::End, &[l]),
        action(moves(), p, GripPart::End, &[]),
        action(moves(), p, GripPart::End, &[Handle(0xFFFF)]),
        action(moves(), p, GripPart::EndXBaseY, &[l]),
        action(ActionKind::Move { multiplier: nan, angle_offset: 0.0 }, p, GripPart::End, &[l]),
        action(ActionKind::Flip, p, GripPart::At, &[l]),
        action(ActionKind::Rotate { own_base: false }, p, GripPart::At, &[l]),
        action(ActionKind::Array { row_offset: 0.0, column_offset: 0.0 }, p, GripPart::At, &[l]),
        action(ActionKind::Stretch { frame: vec![], vertices: vec![], multiplier: 1.0, angle_offset: 0.0 }, p, GripPart::End, &[l]),
        action(ActionKind::PolarStretch, p, GripPart::End, &[l]),
        action(moves(), k, GripPart::At, &[l]),
    ] {
        assert!(add_action(&mut d, "B", &bad).is_err(), "{bad:?}");
    }
    let col = |node, property: &str| LookupColumn { node, property: property.into(), lookup: false, unmatched: String::new() };
    let row = |a: &str, b: &str| vec![vec![a.to_string(), b.to_string()]];
    assert!(set_lookup(&mut d, "B", k, &[col(p, "")], &[]).is_err(), "no lookup column");
    assert!(set_lookup(&mut d, "B", p, &[col(p, ""), col(k, "")], &[]).is_err(), "not a lookup");
    assert!(set_lookup(&mut d, "B", k, &[col(p, ""), col(p, ""), col(k, "")], &[]).is_err(), "twice");
    assert!(set_lookup(&mut d, "B", k, &[col(p, "Angle"), col(k, "")], &[]).is_err());
    assert!(set_lookup(&mut d, "B", k, &[col(p, ""), col(k, "")], &row("-3", "x")).is_err());
    assert!(set_lookup(&mut d, "B", k, &[col(p, ""), col(k, "")], &row("wide", "x")).is_err());
    for bad in ["", "  ", "visibilitystate0", "a\nb"] {
        assert!(add_state(&mut d, "B", bad, NewState::ShowAll).is_err(), "{bad:?}");
    }
    assert!(add_state(&mut d, "B", "New", NewState::Like("None such")).is_err());
    assert!(remove_state(&mut d, "B", "VisibilityState0").is_err(), "the last one");
    assert!(order_states(&mut d, "B", &[]).is_err());
    assert!(set_visible(&mut d, "B", None, &[Handle(0xFFFF)], true).is_err());
    assert_eq!(before.foreign.objects.len(), d.foreign.objects.len());
    assert!(before.foreign.objects.iter().zip(&d.foreign.objects).all(|(a, b)| a.tags == b.tags));
}

#[test]
fn a_reference_changed_elsewhere_is_carried_over() {
    let (mut d, _) = with_lookup();
    finish(&mut d, "B");
    let r = insert(&mut d);
    set(&mut d, r, "Distance1", "20");
    let mut other = d.clone();
    set(&mut other, r, "Distance1", "30");
    let mut plain = d.clone();
    plain.model = other.model.clone();
    carry_references(&mut plain, &other);
    assert_eq!(shown(&plain, r), shown(&other, r));
    assert_eq!(values(&plain, r), values(&other, r));
    assert_eq!(plain.foreign.objects.len(), other.foreign.objects.len());
}

#[test]
fn a_saved_block_lists_the_points_its_frame_has_now() {
    let mut d = drawing();
    let l = line(&mut d, v(0.0, 0.0), v(10.0, 0.0));
    let p = param(&mut d, linear(v(0.0, -3.0), v(10.0, -3.0)), 1);
    act(&mut d, stretch(Vec2::new(8.0, -5.0), Vec2::new(12.0, 8.0)), p, GripPart::End, &[l]);
    // Turned round, its other end is in the frame.
    let mut b = (**d.block("B").unwrap()).clone();
    b.entities.modify(l, |e| e.kind = EntityKind::Line(Line { a: v(10.0, 0.0), b: v(0.0, 0.0) }));
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    finish(&mut d, "B");
    let ActionKind::Stretch { vertices, .. } = &dynamic_block(&d, "B").unwrap().actions[0].kind else { panic!() };
    assert_eq!(vertices, &[(l, vec![0])]);
}

#[test]
fn a_copied_object_gets_a_tag_of_its_own() {
    let mut d = drawing();
    let a = circle(&mut d, v(0.0, 0.0), 1.0);
    let q = param(&mut d, visibility(), 1);
    finish(&mut d, "B");
    // COPY keeps an object's xdata.
    let mut b = (**d.block("B").unwrap()).clone();
    let copy = Entity { handle: d.new_handle(), ..(**b.entities.get(a).unwrap()).clone() };
    let c = copy.handle;
    b.entities.push(copy);
    d.blocks.insert("B".into(), std::sync::Arc::new(b));
    finish(&mut d, "B");
    let tag = |h: Handle| {
        let e = d.block("B").unwrap().entities.get(h).unwrap();
        assert_eq!(e.common.xdata.iter().filter(|t| t.code == 1001).count(), 1);
        let of = |code| e.common.xdata.iter().find(|t| t.code == code).unwrap().value.clone();
        assert_eq!(of(1005), h.hex());
        of(1071)
    };
    assert_ne!(tag(a), tag(c));
    let _ = q;
}
