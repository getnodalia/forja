// SPDX-License-Identifier: MIT OR Apache-2.0
#![cfg(not(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))))]
//! Header variables, tables, extended data, code pages and the entities that need objects, against
//! the DXF they were written from and what the existing bridge reads from the same file.
mod common;

use common::Rng;
use common::oracle::{self, Groups, check, common_groups, entity_groups, handle_of, name_of, variable_groups};
use forja_dwg::Drawing;
use forja_dwg::entity::Entity;
use forja_dwg::vars::{Value, Vars, lineweight};
use forja_dwg::xdata::XItem;
use nodalia_dxf::Tag;

/// A DXF of one section after another; each item is `code value` lines.
#[derive(Default)]
struct Dxf(String);

impl Dxf {
    fn g(&mut self, code: i32, v: impl std::fmt::Display) -> &mut Self {
        self.0.push_str(&format!("{code}\n{v}\n"));
        self
    }
    fn p(&mut self, code: i32, v: [f64; 3]) -> &mut Self {
        for (i, x) in v.into_iter().enumerate() {
            self.g(code + 10 * i as i32, x);
        }
        self
    }
    fn p2(&mut self, code: i32, v: [f64; 2]) -> &mut Self {
        self.g(code, v[0]).g(code + 10, v[1])
    }
    fn section(&mut self, name: &str) -> &mut Self {
        self.g(0, "SECTION").g(2, name)
    }
    fn end(&mut self) -> &mut Self {
        self.g(0, "ENDSEC")
    }
}

fn header(vars: &str) -> Dxf {
    let mut d = Dxf::default();
    d.section("HEADER").g(9, "$ACADVER").g(1, "AC1015").g(9, "$DWGCODEPAGE").g(3, "ANSI_1252");
    d.0.push_str(vars);
    d.end();
    d
}

fn write(d: &Dxf) -> Vec<u8> {
    let bytes: Vec<u8> = d.0.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    common::to_dwg(&bytes)
}

fn read(dwg: &[u8]) -> Drawing {
    let d = forja_dwg::read(dwg).unwrap();
    assert!(d.damaged.is_empty() && d.orphans.is_empty() && d.header_error.is_none(), "{:?} {:?} {:?}", d.damaged, d.orphans, d.header_error);
    d
}

/// Every record of this kind in a table, as the bridge reads it.
fn bridge(dwg: &[u8], section: &str, kind: &str) -> Vec<Vec<Tag>> {
    let dxf = nodalia_dwg::dwg_to_dxf(dwg).unwrap();
    oracle::section(&dxf, section).into_iter().filter(|r| r.0 == kind).map(|r| r.1).collect()
}

fn by_handle<T: Clone>(ours: &[(u64, T)], tags: &[Tag], what: &str) -> T {
    let h = handle_of(tags).unwrap();
    ours.iter().find(|o| o.0 == h).unwrap_or_else(|| panic!("{what}: no record {h:X}")).1.clone()
}

#[test]
fn header_variables() {
    common::each_version(|| {
        const REALS: [&str; 24] = [
            "LTSCALE",
            "TEXTSIZE",
            "TRACEWID",
            "SKETCHINC",
            "FILLETRAD",
            "THICKNESS",
            "PDSIZE",
            "PLINEWID",
            "CHAMFERA",
            "CHAMFERB",
            "CHAMFERC",
            "CHAMFERD",
            "CMLSCALE",
            "CELTSCALE",
            "ELEVATION",
            "PELEVATION",
            "DIMSCALE",
            "DIMASZ",
            "DIMEXO",
            "DIMDLI",
            "DIMEXE",
            "DIMTXT",
            "DIMGAP",
            "DIMLFAC",
        ];
        const INTS: [(&str, u64); 26] = [
            ("ORTHOMODE", 2),
            ("FILLMODE", 2),
            ("QTEXTMODE", 2),
            ("PSLTSCALE", 2),
            ("LIMCHECK", 2),
            ("ANGDIR", 2),
            ("MIRRTEXT", 2),
            ("TILEMODE", 2),
            ("LUPREC", 9),
            ("AUPREC", 9),
            ("AUNITS", 5),
            ("PDMODE", 5),
            ("INSUNITS", 21),
            ("ATTMODE", 3),
            ("ISOLINES", 40),
            ("SURFTAB1", 40),
            ("SURFTAB2", 40),
            ("SPLINESEGS", 40),
            ("USERI1", 900),
            ("USERI5", 900),
            ("DIMTOL", 2),
            ("DIMTIH", 2),
            ("DIMTAD", 4),
            ("DIMDEC", 9),
            ("DIMCLRD", 256),
            ("PLINEGEN", 2),
        ];
        let mut rng = Rng(0x51);
        let mut compared = 0;
        for _ in 0..12 {
            let mut set: Vec<(&str, Vec<Tag>)> = Vec::new();
            for n in REALS {
                set.push((n, vec![Tag::f(40, rng.f(0.25, 90.0).max(0.25))]));
            }
            for (n, max) in INTS {
                set.push((n, vec![Tag::i(70, (rng.next() % max) as i64)]));
            }
            set.push(("LUNITS", vec![Tag::i(70, 1 + (rng.next() % 5) as i64)]));
            for n in ["LIMMIN", "LIMMAX", "PLIMMIN", "PLIMMAX"] {
                set.push((n, vec![Tag::f(10, rng.f(-90.0, 90.0)), Tag::f(20, rng.f(-90.0, 90.0))]));
            }
            for n in ["INSBASE", "UCSORG", "PINSBASE"] {
                set.push((n, (0..3).map(|i| Tag::f(10 + 10 * i, rng.f(-90.0, 90.0))).collect()));
            }
            set.push(("CLAYER", vec![Tag::s(8, "Walls")]));
            set.push(("TEXTSTYLE", vec![Tag::s(7, "Notes")]));
            set.push(("DIMSTYLE", vec![Tag::s(2, "Wide")]));
            set.push(("DIMPOST", vec![Tag::s(1, "<> mm")]));
            let mut vars = String::new();
            for (n, tags) in &set {
                vars.push_str(&format!("9\n${n}\n"));
                for t in tags {
                    vars.push_str(&format!("{}\n{}\n", t.code, t.str()));
                }
            }
            let mut dxf = header(&vars);
            dxf.section("TABLES")
                .g(0, "TABLE")
                .g(2, "STYLE")
                .g(70, 1)
                .g(0, "STYLE")
                .g(2, "Notes")
                .g(70, 0)
                .g(40, 0)
                .g(41, 1)
                .g(3, "txt")
                .g(0, "ENDTAB");
            dxf.g(0, "TABLE").g(2, "LAYER").g(70, 1).g(0, "LAYER").g(2, "Walls").g(70, 0).g(62, 1).g(6, "CONTINUOUS").g(0, "ENDTAB");
            dxf.g(0, "TABLE").g(2, "DIMSTYLE").g(70, 1).g(0, "DIMSTYLE").g(2, "Wide").g(70, 0).g(0, "ENDTAB").end();
            dxf.g(0, "EOF");
            let dwg = write(&dxf);
            let d = read(&dwg);
            for (n, tags) in &set {
                check(&format!("${n}, source"), &variable_groups(&d, n, &d.header[n], tags), tags);
            }
            let theirs = oracle::header(&nodalia_dwg::dwg_to_dxf(&dwg).unwrap());
            for (n, v) in &d.header {
                // The multiline style is an object, not a table record, and the bridge counts a handle
                // more when it writes its DXF.
                if matches!(*n, "CMLSTYLE" | "HANDSEED") {
                    continue;
                }
                if let Some(tags) = theirs.get(*n) {
                    check(&format!("${n}, bridge"), &variable_groups(&d, n, v, tags), tags);
                    compared += 1;
                }
            }
        }
        assert!(compared >= 12 * 100, "{compared}");
    });
}

/// The variable each group of a DIMSTYLE holds.
const DIMSTYLE: [(i32, &str); 61] = [
    (3, "DIMPOST"),
    (4, "DIMAPOST"),
    (40, "DIMSCALE"),
    (41, "DIMASZ"),
    (42, "DIMEXO"),
    (43, "DIMDLI"),
    (44, "DIMEXE"),
    (45, "DIMRND"),
    (46, "DIMDLE"),
    (47, "DIMTP"),
    (48, "DIMTM"),
    (140, "DIMTXT"),
    (141, "DIMCEN"),
    (142, "DIMTSZ"),
    (143, "DIMALTF"),
    (144, "DIMLFAC"),
    (145, "DIMTVP"),
    (146, "DIMTFAC"),
    (147, "DIMGAP"),
    (148, "DIMALTRND"),
    (71, "DIMTOL"),
    (72, "DIMLIM"),
    (73, "DIMTIH"),
    (74, "DIMTOH"),
    (75, "DIMSE1"),
    (76, "DIMSE2"),
    (77, "DIMTAD"),
    (78, "DIMZIN"),
    (79, "DIMAZIN"),
    (170, "DIMALT"),
    (171, "DIMALTD"),
    (172, "DIMTOFL"),
    (173, "DIMSAH"),
    (174, "DIMTIX"),
    (175, "DIMSOXD"),
    (176, "DIMCLRD"),
    (177, "DIMCLRE"),
    (178, "DIMCLRT"),
    (179, "DIMADEC"),
    (271, "DIMDEC"),
    (272, "DIMTDEC"),
    (273, "DIMALTU"),
    (274, "DIMALTTD"),
    (275, "DIMAUNIT"),
    (276, "DIMFRAC"),
    (277, "DIMLUNIT"),
    (278, "DIMDSEP"),
    (279, "DIMTMOVE"),
    (280, "DIMJUST"),
    (281, "DIMSD1"),
    (282, "DIMSD2"),
    (283, "DIMTOLJ"),
    (284, "DIMTZIN"),
    (285, "DIMALTZ"),
    (286, "DIMALTTZ"),
    (288, "DIMUPT"),
    (289, "DIMATFIT"),
    (371, "DIMLWD"),
    (372, "DIMLWE"),
    (340, "DIMTXSTY"),
    (342, "DIMBLK"),
];

fn dim_groups(d: &Drawing, vars: &Vars, only: &[Tag]) -> Groups {
    let mut g = Groups::default();
    for (code, name) in DIMSTYLE {
        if code == 342 || !only.iter().any(|t| t.code == code) {
            continue;
        }
        match &vars[name] {
            Value::Int(n) => g.n(code, *n as f64),
            Value::Real(r) => g.n(code, *r),
            Value::Text(s) => g.s(code, s),
            Value::Handle(h) if code == 340 => {
                // By handle in one, by name in the other.
                let theirs = only.iter().find(|t| t.code == 340).unwrap().str();
                let ours = if d.text_styles.values().any(|s| s.name == theirs) { name_of(d, *h).unwrap() } else { format!("{:X}", h.unwrap_or(0)) };
                g.s(code, &ours);
            }
            v => panic!("{name}: {v:?}"),
        }
    }
    g
}

#[test]
fn dimension_styles() {
    common::each_version(|| {
        let mut rng = Rng(0x71);
        for _ in 0..12 {
            let mut dxf = header("");
            dxf.section("TABLES").g(0, "TABLE").g(2, "DIMSTYLE").g(70, 5);
            let mut set: Vec<Vec<Tag>> = Vec::new();
            for i in 0..5 {
                dxf.g(0, "DIMSTYLE").g(2, format!("Style{i}")).g(70, 0);
                let mut tags = Vec::new();
                for (code, _) in DIMSTYLE {
                    let tag = match code {
                        3 | 4 => Tag::s(code, ["<> mm", "[]", ""][(rng.next() % 3) as usize]),
                        40..=48 | 140..=148 => Tag::f(code, rng.f(0.25, 20.0)),
                        71..=76 | 170 | 172..=175 | 281 | 282 | 288 => Tag::i(code, (rng.next() % 2) as i64),
                        278 => Tag::i(code, [44, 46][(rng.next() % 2) as usize]),
                        371 | 372 => Tag::i(code, [-2, -1, 13, 50, 211][(rng.next() % 5) as usize]),
                        176..=178 => Tag::i(code, (rng.next() % 257) as i64),
                        340.. => continue,
                        _ => Tag::i(code, 1 + (rng.next() % 3) as i64),
                    };
                    dxf.g(code, tag.str());
                    tags.push(tag);
                }
                set.push(tags);
            }
            dxf.g(0, "ENDTAB").end().g(0, "EOF");
            let dwg = write(&dxf);
            let d = read(&dwg);
            for (i, tags) in set.iter().enumerate() {
                let s = d.dim_styles.values().find(|s| s.name == format!("Style{i}")).unwrap();
                check(&format!("{}, source", s.name), &dim_groups(&d, &s.vars, tags), tags);
            }
            for tags in bridge(&dwg, "TABLES", "DIMSTYLE") {
                let s = &d.dim_styles[&handle_of(&tags).unwrap()];
                check(&format!("{}, bridge", s.name), &dim_groups(&d, &s.vars, &tags), &tags);
            }
        }
    });
}

#[test]
fn layers_line_types_text_styles_and_applications() {
    common::each_version(|| {
        let mut rng = Rng(0x91);
        for _ in 0..12 {
            let mut dxf = header("");
            dxf.section("TABLES").g(0, "TABLE").g(2, "LTYPE").g(70, 6);
            let mut dashes: Vec<Vec<f64>> = Vec::new();
            for i in 0..6 {
                let n = rng.next() % 13;
                let list: Vec<f64> = (0..n).map(|_| [0.0, rng.f(0.1, 5.0), -rng.f(0.1, 5.0)][(rng.next() % 3) as usize]).collect();
                dxf.g(0, "LTYPE").g(2, format!("Lt{i}")).g(70, 0).g(3, "__ . __").g(72, 65).g(73, n).g(40, list.iter().map(|x| x.abs()).sum::<f64>());
                list.iter().for_each(|x| {
                    dxf.g(49, x).g(74, 0);
                });
                dashes.push(list);
            }
            dxf.g(0, "ENDTAB").g(0, "TABLE").g(2, "STYLE").g(70, 3);
            for i in 0..3 {
                dxf.g(0, "STYLE")
                    .g(2, format!("St{i}"))
                    .g(70, (rng.next() % 2) * 4)
                    .g(40, rng.f(0.0, 9.0))
                    .g(41, rng.f(0.5, 2.0))
                    .g(50, rng.f(0.0, 80.0));
                dxf.g(71, (rng.next() % 4) * 2).g(42, rng.f(0.5, 9.0)).g(3, "simplex.shx").g(4, ["", "big.shx"][(rng.next() % 2) as usize]);
            }
            dxf.g(0, "ENDTAB").g(0, "TABLE").g(2, "LAYER").g(70, 6);
            let mut layers = Vec::new();
            for i in 0..6 {
                let (flags, color) = (rng.next() % 8, 1 + (rng.next() % 255) as i64);
                let color = if rng.next().is_multiple_of(3) { -color } else { color };
                let weight = [-3, 0, 25, 211][(rng.next() % 4) as usize];
                let plots = rng.next() % 2;
                dxf.g(0, "LAYER").g(2, format!("La{i}")).g(70, flags).g(62, color).g(6, format!("Lt{i}")).g(290, plots).g(370, weight);
                layers.push((flags, color, weight, plots));
            }
            dxf.g(0, "ENDTAB").g(0, "TABLE").g(2, "APPID").g(70, 1).g(0, "APPID").g(2, "FORJA").g(70, 0).g(0, "ENDTAB").end().g(0, "EOF");
            let dwg = write(&dxf);
            let d = read(&dwg);
            for (i, (flags, color, weight, plots)) in layers.into_iter().enumerate() {
                let l = d.layers.values().find(|l| l.name == format!("La{i}")).unwrap();
                assert_eq!((l.frozen, l.frozen_in_new, l.locked), (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0), "{l:?}");
                assert_eq!((l.off, i64::from(l.color)), (color < 0, color.abs()));
                assert_eq!((lineweight(l.lineweight), u64::from(l.plot)), (weight, plots));
                assert_eq!(name_of(&d, l.linetype).unwrap(), format!("Lt{i}"));
                let t = &d.linetypes[&l.linetype.unwrap()];
                assert_eq!(t.dashes.iter().map(|x| x.length).collect::<Vec<_>>(), dashes[i]);
            }
            assert!(d.app_ids.values().any(|a| a.name == "FORJA"));
            for tags in bridge(&dwg, "TABLES", "LTYPE") {
                let t = &d.linetypes[&handle_of(&tags).unwrap()];
                let mut g = Groups::default();
                g.s(2, &t.name);
                g.sd(3, &t.description, "");
                g.n(40, t.length);
                g.n(73, t.dashes.len() as f64);
                t.dashes.iter().for_each(|x| g.n(49, x.length));
                check(&t.name, &g, &tags);
            }
            for tags in bridge(&dwg, "TABLES", "STYLE") {
                let s = &d.text_styles[&handle_of(&tags).unwrap()];
                let mut g = Groups::default();
                g.s(2, &s.name);
                g.n(70, f64::from(u8::from(s.shape_file)) + 4.0 * f64::from(u8::from(s.vertical)));
                g.n(40, s.height);
                g.n(41, s.width_factor);
                g.n(50, s.oblique.to_degrees());
                g.n(71, s.generation);
                g.n(42, s.last_height);
                g.s(3, &s.font);
                g.sd(4, &s.big_font, "");
                check(&s.name, &g, &tags);
            }
        }
    });
}

#[test]
fn line_types_with_texts_and_shapes() {
    common::each_version(|| {
        let mut dxf = header("");
        dxf.section("TABLES")
            .g(0, "TABLE")
            .g(2, "STYLE")
            .g(70, 1)
            .g(0, "STYLE")
            .g(5, "50")
            .g(2, "Notes")
            .g(70, 0)
            .g(40, 0)
            .g(41, 1)
            .g(3, "txt")
            .g(0, "ENDTAB");
        dxf.g(0, "TABLE").g(2, "LTYPE").g(70, 1).g(0, "LTYPE").g(2, "GAS").g(70, 0).g(3, "Gas line").g(72, 65).g(73, 4).g(40, 1.95);
        dxf.g(49, 0.5).g(74, 0);
        dxf.g(49, -0.2).g(74, 10).g(75, 0).g(340, "50").g(46, 0.1).g(50, 30).g(44, -0.1).g(45, -0.05).g(9, "GAS");
        dxf.g(49, -0.25).g(74, 3).g(75, 0).g(340, "50").g(46, 0.2).g(50, 0).g(44, 0.3).g(45, 0.4).g(9, "Ñ2");
        dxf.g(49, -1).g(74, 4).g(75, 132).g(340, "50").g(46, 0.7).g(50, 0).g(44, 0.5).g(45, 0.6);
        dxf.g(0, "ENDTAB").end().g(0, "EOF");
        let d = read(&write(&dxf));
        let t = d.linetypes.values().find(|t| t.name == "GAS").unwrap();
        let got: Vec<_> = t.dashes.iter().map(|x| (x.length, x.flags, x.shape, x.text.as_str(), x.offset, x.scale)).collect();
        assert_eq!(got[1..], [(-0.2, 2, 0, "GAS", [-0.1, -0.05], 0.1), (-0.25, 3, 0, "Ñ2", [0.3, 0.4], 0.2), (-1.0, 4, 132, "", [0.5, 0.6], 0.7)]);
        assert!((t.dashes[1].rotation - 30f64.to_radians()).abs() < 1e-12);
        assert_eq!(name_of(&d, t.dashes[1].style).as_deref(), Some("Notes"));
    });
}

#[test]
fn views_viewport_configurations_and_coordinate_systems() {
    common::each_version(|| {
        let mut rng = Rng(0xA1);
        for _ in 0..12 {
            let mut dxf = header("");
            let mut r = |a: f64, b: f64| rng.f(a, b);
            dxf.section("TABLES").g(0, "TABLE").g(2, "VPORT").g(70, 2);
            for name in ["*ACTIVE", "Pair"] {
                dxf.g(0, "VPORT").g(2, name).g(70, 0).p2(10, [0.0, 0.0]).p2(11, [0.5, 1.0]).p2(12, [r(-9.0, 9.0), r(-9.0, 9.0)]);
                dxf.p2(13, [r(-9.0, 9.0), 1.0])
                    .p2(14, [r(0.5, 9.0), 1.0])
                    .p2(15, [r(0.5, 9.0), 2.0])
                    .p(16, [r(0.5, 1.0), 0.0, 1.0])
                    .p(17, [r(-9.0, 9.0), 1.0, 2.0]);
                dxf.g(40, r(1.0, 90.0)).g(41, r(0.5, 3.0)).g(42, r(20.0, 90.0)).g(43, 0).g(44, 0).g(50, r(0.0, 80.0)).g(51, r(0.0, 80.0));
                dxf.g(71, 0).g(72, 1000).g(73, 1).g(74, 3).g(75, 1).g(76, 1).g(77, 0).g(78, 0);
            }
            dxf.g(0, "ENDTAB").g(0, "TABLE").g(2, "VIEW").g(70, 1);
            dxf.g(0, "VIEW").g(2, "Front").g(70, 1).g(40, r(1.0, 90.0)).p2(10, [r(-9.0, 9.0), 3.0]).g(41, r(1.0, 90.0));
            dxf.p(11, [r(0.5, 1.0), 1.0, 0.0]).p(12, [r(-9.0, 9.0), 5.0, 6.0]).g(42, r(20.0, 90.0)).g(43, 0).g(44, 0).g(50, r(0.0, 80.0)).g(71, 0);
            dxf.g(0, "ENDTAB").g(0, "TABLE").g(2, "UCS").g(70, 1);
            dxf.g(0, "UCS")
                .g(2, "Tilted")
                .g(70, 0)
                .p(10, [r(-9.0, 9.0), 1.0, 2.0])
                .p(11, [0.6, 0.8, 0.0])
                .p(12, [-0.8, 0.6, 0.0])
                .g(0, "ENDTAB")
                .end()
                .g(0, "EOF");
            let dwg = write(&dxf);
            let d = read(&dwg);
            let source = oracle::section(dxf.0.as_bytes(), "TABLES");
            let of = |kind: &str, name: &str| {
                source.iter().find(|s| s.0 == kind && s.1.iter().any(|t| t.code == 2 && t.str() == name)).map(|s| s.1.clone())
            };

            let ours: Vec<(u64, Groups)> = d
                .vports
                .iter()
                .map(|v| {
                    let mut g = Groups::default();
                    g.s(2, &v.name);
                    g.p2(10, v.corners[0]);
                    g.p2(11, v.corners[1]);
                    g.p2(12, v.camera.center);
                    g.p2(13, v.snap_base);
                    g.p2(14, v.snap_spacing);
                    g.p2(15, v.grid_spacing);
                    g.p(16, v.camera.direction);
                    g.p(17, v.camera.target);
                    g.n(40, v.camera.height);
                    g.n(42, v.camera.lens);
                    g.n(50, v.snap_rotation.to_degrees());
                    g.n(51, v.camera.twist.to_degrees());
                    g.b(75, v.snap);
                    g.b(76, v.grid);
                    // The aspect, not the width.
                    g.n(41, v.camera.width / v.camera.height);
                    (v.handle, g)
                })
                .collect();
            assert!(d.vports.len() >= 2, "{:?}", d.vports);
            for v in &d.vports {
                let g = &ours.iter().find(|o| o.0 == v.handle).unwrap().1;
                if let Some(tags) = of("VPORT", &v.name.to_uppercase()).or_else(|| of("VPORT", &v.name)) {
                    check(&format!("viewport {}, source", v.name), g, &tags);
                }
            }
            for tags in bridge(&dwg, "TABLES", "VPORT") {
                check("viewport, bridge", &by_handle(&ours, &tags, "viewport"), &tags);
            }
            let ours: Vec<(u64, Groups)> = d
                .views
                .iter()
                .map(|v| {
                    let mut g = Groups::default();
                    g.s(2, &v.name);
                    g.n(70, u8::from(v.paper_space));
                    g.n(40, v.camera.height);
                    g.n(41, v.camera.width);
                    g.p2(10, v.camera.center);
                    g.p(11, v.camera.direction);
                    g.p(12, v.camera.target);
                    g.n(42, v.camera.lens);
                    g.n(50, v.camera.twist.to_degrees());
                    (v.handle, g)
                })
                .collect();
            assert_eq!(ours.len(), 1);
            check("view, source", &ours[0].1, &of("VIEW", "Front").unwrap());
            for tags in bridge(&dwg, "TABLES", "VIEW") {
                check("view, bridge", &by_handle(&ours, &tags, "view"), &tags);
            }
            assert_eq!(d.ucss.len(), 1);
            let mut g = Groups::default();
            g.s(2, &d.ucss[0].name);
            g.p(10, d.ucss[0].origin);
            g.p(11, d.ucss[0].x_axis);
            g.p(12, d.ucss[0].y_axis);
            check("coordinate system, source", &g, &of("UCS", "Tilted").unwrap());
            for tags in bridge(&dwg, "TABLES", "UCS") {
                check("coordinate system, bridge", &g, &tags);
            }
        }
    });
}

#[test]
fn extended_data() {
    common::each_version(|| {
        let mut rng = Rng(0xB1);
        let mut dxf = header("");
        dxf.section("TABLES")
            .g(0, "TABLE")
            .g(2, "APPID")
            .g(70, 2)
            .g(0, "APPID")
            .g(2, "FORJA")
            .g(70, 0)
            .g(0, "APPID")
            .g(2, "OTHER")
            .g(70, 0)
            .g(0, "ENDTAB")
            .end();
        dxf.section("ENTITIES");
        let mut expected = Vec::new();
        for _ in 0..40 {
            dxf.g(0, "LINE").g(8, "0").p(10, [0.0; 3]).p(11, [1.0; 3]);
            let mut blocks = Vec::new();
            for app in ["FORJA", "OTHER"] {
                dxf.g(1001, app);
                let (r, p) = (rng.f(-9.0, 9.0), [rng.f(-9.0, 9.0), rng.f(-9.0, 9.0), 1.0]);
                let (s, l) = (rng.next() as i16, rng.next() as i32);
                dxf.g(1000, "Año").g(1002, "{").g(1040, r).g(1070, s).g(1071, l).p(1010, p).g(1002, "}").g(1041, r).g(1042, r);
                blocks.push((
                    app,
                    vec![
                        XItem::Text("Año".into()),
                        XItem::Open,
                        XItem::Real(1040, r),
                        XItem::Short(s),
                        XItem::Long(l),
                        XItem::Point(1010, p),
                        XItem::Close,
                        XItem::Real(1041, r),
                        XItem::Real(1042, r),
                    ],
                ));
            }
            expected.push(blocks);
        }
        dxf.end().g(0, "EOF");
        let d = read(&write(&dxf));
        assert_eq!(d.entities.len(), expected.len());
        for (e, blocks) in d.entities.iter().zip(expected) {
            let ours: Vec<(&str, Vec<XItem>)> = e.common().xdata.iter().map(|x| (d.app_ids[&x.app].name.as_str(), x.items.clone())).collect();
            assert_eq!(ours, blocks);
        }
    });
}

#[test]
fn text_in_the_files_code_page() {
    common::each_version(|| {
        for (page, bytes, text) in [
            ("ANSI_1252", &b"A\xF1o \x80"[..], "Año €"),
            ("ANSI_1251", b"\xCF\xEB\xE0\xED", "План"),
            ("ANSI_1250", b"\x8Elu\x9D", "Žluť"),
            ("ANSI_1253", b"\xD3\xF7\xDD", "Σχέ"),
            ("ANSI_932", b"\x90\x7D\x96\xCA", "図面"),
            ("ANSI_1252", b"\\U+56F3 x", "図 x"),
        ] {
            let mut dxf = Dxf::default();
            dxf.section("HEADER").g(9, "$ACADVER").g(1, "AC1015").g(9, "$DWGCODEPAGE").g(3, page).end();
            dxf.section("ENTITIES").g(0, "TEXT").g(8, "0").p(10, [0.0; 3]).g(40, 1);
            let mut raw = dxf.0.into_bytes();
            raw.extend_from_slice(b"1\n");
            raw.extend_from_slice(bytes);
            raw.extend_from_slice(b"\n0\nENDSEC\n0\nEOF\n");
            let dwg = common::to_dwg(&raw);
            let d = read(&dwg);
            let Entity::Text(t) = &d.entities[0] else { panic!("{:?}", d.entities) };
            assert_eq!(t.value, text, "{page}, the file says {}", d.codepage);
        }
    });
}

#[test]
fn drawing_units_system() {
    common::each_version(|| {
        for (value, metric) in [(0, 0), (1, 1)] {
            let dwg = write(header(&format!("9\n$MEASUREMENT\n70\n{value}\n")).g(0, "EOF"));
            assert_eq!(read(&dwg).header.get("MEASUREMENT"), Some(&Value::Int(metric)));
        }
    });
}

#[test]
fn multilines_viewports_images_and_wipeouts() {
    common::each_version(|| {
        let mut rng = Rng(0xC1);
        for _ in 0..12 {
            let mut r = |a: f64, b: f64| rng.f(a, b);
            let mut dxf = header("");
            dxf.section("ENTITIES");
            dxf.g(0, "MLINE")
                .g(100, "AcDbEntity")
                .g(8, "0")
                .g(100, "AcDbMline")
                .g(2, "Standard")
                .g(40, r(0.5, 9.0))
                .g(70, 1)
                .g(71, 1)
                .g(72, 3)
                .g(73, 2);
            dxf.p(10, [1.0, 2.0, 0.0]).p(210, [0.0, 0.0, 1.0]);
            for _ in 0..3 {
                dxf.p(11, [r(-9.0, 9.0), r(-9.0, 9.0), 0.0]).p(12, [0.6, 0.8, 0.0]).p(13, [-0.8, 0.6, 0.0]);
                for _ in 0..2 {
                    dxf.g(74, 2).g(41, r(-3.0, 3.0)).g(41, 0).g(75, 0);
                }
            }
            for on in [1, 2] {
                dxf.g(0, "VIEWPORT")
                    .g(100, "AcDbEntity")
                    .g(67, 1)
                    .g(8, "0")
                    .g(100, "AcDbViewport")
                    .p(10, [r(-9.0, 9.0), r(-9.0, 9.0), 0.0])
                    .g(40, r(1.0, 90.0))
                    .g(41, r(1.0, 90.0));
                dxf.g(68, on)
                    .g(69, on)
                    .p2(12, [r(-9.0, 9.0), 1.0])
                    .p2(13, [1.0, 2.0])
                    .p2(14, [0.5, 0.5])
                    .p2(15, [2.0, r(0.5, 9.0)])
                    .p(16, [0.0, 0.0, 1.0]);
                dxf.p(17, [r(-9.0, 9.0), 0.0, 0.0])
                    .g(42, 50)
                    .g(43, 0)
                    .g(44, 0)
                    .g(45, r(1.0, 90.0))
                    .g(50, r(0.0, 80.0))
                    .g(51, r(0.0, 80.0))
                    .g(72, 100)
                    .g(90, 32864 + 16384);
            }
            for (kind, class) in [("IMAGE", "AcDbRasterImage"), ("WIPEOUT", "AcDbWipeout")] {
                dxf.g(0, kind)
                    .g(100, "AcDbEntity")
                    .g(8, "0")
                    .g(100, class)
                    .g(90, 0)
                    .p(10, [r(-9.0, 9.0), 1.0, 0.0])
                    .p(11, [r(0.1, 1.0), 0.0, 0.0])
                    .p(12, [0.0, r(0.1, 1.0), 0.0]);
                dxf.p2(13, [640.0, 480.0]).g(340, "0").g(70, 7).g(280, 1).g(281, 40).g(282, 60).g(283, 10).g(360, "0");
                if kind == "IMAGE" {
                    dxf.g(71, 1).g(91, 2).p2(14, [-0.5, -0.5]).p2(14, [r(9.0, 90.0), 80.0]);
                } else {
                    dxf.g(71, 2)
                        .g(91, 5)
                        .p2(14, [-0.5, -0.5])
                        .p2(14, [0.5, -0.5])
                        .p2(14, [r(0.1, 0.5), 0.5])
                        .p2(14, [-0.5, 0.5])
                        .p2(14, [-0.5, -0.5]);
                }
            }
            dxf.end().g(0, "EOF");
            let dwg = write(&dxf);
            let d = read(&dwg);
            let kinds: Vec<&str> = d.entities.iter().map(|e| entity_groups(&d, e).0).collect();
            for kind in ["MLINE", "VIEWPORT", "IMAGE", "WIPEOUT"] {
                assert!(kinds.contains(&kind), "{kinds:?}, skipped {:?}", d.skipped);
            }
            let source: Vec<_> = oracle::section(dxf.0.as_bytes(), "ENTITIES");
            let mut used = vec![false; source.len()];
            for tags in ["MLINE", "VIEWPORT", "IMAGE", "WIPEOUT"].iter().flat_map(|k| bridge(&dwg, "ENTITIES", k)) {
                let e = d.entities.iter().find(|e| Some(e.common().handle) == handle_of(&tags)).unwrap();
                let (kind, g) = entity_groups(&d, e);
                check(&format!("{kind}, bridge"), &common_groups(&d, e.common()), &tags);
                check(&format!("{kind}, bridge"), &g, &tags);
                if let Some(i) = (0..source.len()).find(|i| source[*i].0 == kind && !used[*i]) {
                    used[i] = true;
                    check(&format!("{kind}, source"), &g, &source[i].1);
                }
            }
            assert!(used.iter().all(|u| *u), "{used:?} {kinds:?}");
        }
    });
}

#[test]
fn viewports_know_their_frozen_layers_and_clip() {
    common::each_version(|| {
        let mut dxf = header("");
        dxf.section("TABLES").g(0, "TABLE").g(2, "LAYER").g(70, 2);
        for (h, name) in [("50", "L1"), ("51", "L2")] {
            dxf.g(0, "LAYER").g(5, h).g(2, name).g(70, 0).g(62, 1).g(6, "CONTINUOUS");
        }
        dxf.g(0, "ENDTAB").end().section("ENTITIES");
        dxf.g(0, "VIEWPORT")
            .g(5, 60)
            .g(100, "AcDbEntity")
            .g(67, 1)
            .g(8, "0")
            .g(100, "AcDbViewport")
            .p(10, [1.0, 1.0, 0.0])
            .g(40, 5)
            .g(41, 6)
            .g(68, 2)
            .g(69, 2);
        dxf.p2(12, [1.0, 1.0]).g(42, 50).g(45, 9).g(331, 50).g(331, 51).g(90, 65536).g(340, 61);
        dxf.g(0, "CIRCLE").g(5, 61).g(100, "AcDbEntity").g(67, 1).g(8, "0").g(100, "AcDbCircle").p(10, [1.0, 1.0, 0.0]).g(40, 2);
        dxf.end().g(0, "EOF");
        let d = read(&write(&dxf));
        let v = d.entities.iter().find_map(|e| if let Entity::Viewport(v) = e { Some(v) } else { None }).unwrap();
        assert_eq!(v.frozen_layers.iter().map(|h| d.layers[h].name.as_str()).collect::<Vec<_>>(), ["L1", "L2"]);
        assert_eq!((v.clip_boundary, v.common.paper_space), (Some(0x61), true));
    });
}
