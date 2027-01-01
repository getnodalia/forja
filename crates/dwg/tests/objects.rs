// SPDX-License-Identifier: MIT OR Apache-2.0
#![cfg(not(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))))]
//! Dictionaries, layouts, groups, extension records and the like, against the DXF they were written
//! from and what the existing bridge reads from the same file, and damaged copies of a drawing with
//! every table and object.
mod common;

use common::Rng;
use common::oracle::{self, Groups, check, handle_of};
use forja_dwg::objects::{Object, ObjectData, XValue};
use nodalia_dxf::Tag;

struct Dxf(String);

impl Dxf {
    fn g(&mut self, code: i32, v: impl std::fmt::Display) -> &mut Self {
        self.0.push_str(&format!("{code}\n{v}\n"));
        self
    }
    fn p(&mut self, code: i32, v: &[f64]) -> &mut Self {
        for (i, x) in v.iter().enumerate() {
            self.g(code + 10 * i as i32, x);
        }
        self
    }
    fn dictionary(&mut self, handle: &str, owner: &str, entries: &[(&str, &str)]) -> &mut Self {
        self.g(0, "DICTIONARY").g(5, handle).g(330, owner).g(100, "AcDbDictionary").g(281, 1);
        for (name, h) in entries {
            self.g(3, name).g(350, h);
        }
        self
    }
}

/// A drawing with every table and object this reader knows, with random values.
fn drawing(rng: &mut Rng) -> String {
    let mut n = |a: f64, b: f64| rng.f(a, b);
    let mut d = Dxf(String::new());
    d.g(0, "SECTION").g(2, "HEADER").g(9, "$ACADVER").g(1, "AC1015").g(0, "ENDSEC");
    d.g(0, "SECTION").g(2, "TABLES");
    d.g(0, "TABLE").g(2, "APPID").g(70, 1).g(0, "APPID").g(2, "FORJA").g(70, 0).g(0, "ENDTAB");
    d.g(0, "TABLE").g(2, "LTYPE").g(70, 1).g(0, "LTYPE").g(2, "GAS").g(70, 0).g(3, "Gas").g(72, 65).g(73, 2).g(40, 1);
    d.g(49, 0.5).g(74, 0).g(49, -0.5).g(74, 2).g(75, 0).g(340, 0).g(46, 0.1).g(50, 0).g(44, 0).g(45, 0).g(9, "GAS").g(0, "ENDTAB");
    d.g(0, "TABLE").g(2, "LAYER").g(70, 1).g(0, "LAYER").g(2, "Walls").g(70, 0).g(62, 1).g(6, "GAS").g(0, "ENDTAB");
    d.g(0, "TABLE").g(2, "DIMSTYLE").g(70, 1).g(0, "DIMSTYLE").g(2, "Wide").g(70, 0).g(40, n(1.0, 9.0)).g(0, "ENDTAB");
    d.g(0, "TABLE")
        .g(2, "VIEW")
        .g(70, 1)
        .g(0, "VIEW")
        .g(2, "V")
        .g(70, 0)
        .g(40, 5)
        .p(10, &[1.0, 2.0])
        .g(41, 6)
        .p(11, &[0.0, 0.0, 1.0])
        .g(42, 50)
        .g(0, "ENDTAB");
    d.g(0, "TABLE")
        .g(2, "UCS")
        .g(70, 1)
        .g(0, "UCS")
        .g(2, "U")
        .g(70, 0)
        .p(10, &[1.0, 2.0, 3.0])
        .p(11, &[1.0, 0.0, 0.0])
        .p(12, &[0.0, 1.0, 0.0])
        .g(0, "ENDTAB");
    d.g(0, "ENDSEC").g(0, "SECTION").g(2, "ENTITIES");
    for h in ["100", "101"] {
        d.g(0, "LINE").g(5, h).g(8, "Walls").p(10, &[0.0; 3]).p(11, &[1.0; 3]).g(1001, "FORJA").g(1000, "note").g(1040, n(0.0, 9.0));
    }
    d.g(0, "MLINE")
        .g(100, "AcDbEntity")
        .g(8, "0")
        .g(100, "AcDbMline")
        .g(2, "Standard")
        .g(40, 1)
        .g(70, 1)
        .g(71, 1)
        .g(72, 2)
        .g(73, 2)
        .p(10, &[0.0; 3])
        .p(210, &[0.0, 0.0, 1.0]);
    for _ in 0..2 {
        d.p(11, &[n(0.0, 9.0), 1.0, 0.0])
            .p(12, &[1.0, 0.0, 0.0])
            .p(13, &[0.0, 1.0, 0.0])
            .g(74, 2)
            .g(41, 0.5)
            .g(41, 0)
            .g(75, 0)
            .g(74, 2)
            .g(41, 0.5)
            .g(41, 0)
            .g(75, 0);
    }
    d.g(0, "WIPEOUT")
        .g(100, "AcDbEntity")
        .g(8, "0")
        .g(100, "AcDbWipeout")
        .g(90, 0)
        .p(10, &[0.0; 3])
        .p(11, &[1.0, 0.0, 0.0])
        .p(12, &[0.0, 1.0, 0.0])
        .p(13, &[1.0, 1.0]);
    d.g(70, 7).g(280, 1).g(281, 50).g(282, 50).g(283, 0).g(71, 1).g(91, 2).p(14, &[-0.5, -0.5]).p(14, &[0.5, 0.5]);
    d.g(0, "ENDSEC").g(0, "SECTION").g(2, "OBJECTS");
    let root = [
        ("ACAD_GROUP", "200"),
        ("ACAD_MLINESTYLE", "201"),
        ("Año", "202"),
        ("ACAD_IMAGE_DICT", "203"),
        ("ACAD_SCALELIST", "204"),
        ("ORDER", "211"),
        ("ACAD_LAYOUT", "220"),
        ("RASTER", "230"),
        ("WIPE", "231"),
        ("CLIP", "232"),
    ];
    d.dictionary("C", "0", &root).dictionary("200", "C", &[("G1", "205")]).dictionary("201", "C", &[("Wall", "206"), ("Standard", "212")]);
    d.dictionary("203", "C", &[("pic", "207")]).dictionary("204", "C", &[("A0", "208")]).dictionary("220", "C", &[("Plan", "221")]);
    d.g(0, "GROUP").g(5, 205).g(330, 200).g(100, "AcDbGroup").g(300, "desc").g(70, 0).g(71, 1).g(340, 100).g(340, 101);
    for (h, name) in [(206, "WALL"), (212, "STANDARD")] {
        d.g(0, "MLINESTYLE")
            .g(5, h)
            .g(330, 201)
            .g(100, "AcDbMlineStyle")
            .g(2, name)
            .g(70, 0)
            .g(3, "Muro")
            .g(62, 3)
            .g(51, n(10.0, 170.0))
            .g(52, n(10.0, 170.0))
            .g(71, 2);
        d.g(49, n(0.1, 9.0)).g(62, 1).g(6, "BYLAYER").g(49, n(-9.0, 0.0)).g(62, 5).g(6, "BYLAYER");
    }
    d.g(0, "XRECORD")
        .g(5, 202)
        .g(330, "C")
        .g(100, "AcDbXrecord")
        .g(280, 1)
        .g(1, "hello")
        .p(10, &[n(0.0, 9.0), n(0.0, 9.0), 3.0])
        .g(40, n(0.0, 9.0))
        .g(70, -7)
        .g(90, 70000);
    d.g(290, 1).g(280, 9).g(330, 100).g(310, "0AFF").g(160, 5_000_000_000i64).g(300, "tail");
    d.g(0, "IMAGEDEF")
        .g(5, 207)
        .g(330, 203)
        .g(100, "AcDbRasterImageDef")
        .g(90, 0)
        .g(1, "pic.png")
        .p(10, &[640.0, n(1.0, 900.0).round()])
        .p(11, &[n(0.1, 1.0), 0.25])
        .g(280, 1)
        .g(281, 0);
    d.g(0, "SCALE").g(5, 208).g(330, 204).g(100, "AcDbScale").g(70, 0).g(300, "1:50").g(140, n(1.0, 9.0)).g(141, n(1.0, 90.0)).g(290, 0);
    d.g(0, "SORTENTSTABLE").g(5, 211).g(330, "C").g(100, "AcDbSortentsTable").g(330, "1F").g(331, 100).g(5, 101).g(331, 101).g(5, 100);
    d.g(0, "LAYOUT").g(5, 221).g(330, 220).g(100, "AcDbPlotSettings").g(1, "setup").g(2, "printer").g(4, "ISO_A3").g(6, "V").g(7, "mono.ctb");
    for c in 40..50 {
        d.g(c, n(0.5, 400.0));
    }
    d.g(140, n(0.0, 9.0)).g(141, n(0.0, 9.0)).g(142, n(1.0, 9.0)).g(143, n(1.0, 90.0)).g(70, 688).g(72, 1).g(73, 3).g(74, 4).g(75, 16);
    d.g(147, n(0.1, 2.0)).g(148, n(0.0, 9.0)).g(149, n(0.0, 9.0)).g(100, "AcDbLayout").g(1, "Plan").g(70, 1).g(71, 1);
    d.p(10, &[n(-9.0, 0.0), -2.0])
        .p(11, &[n(1.0, 420.0), 297.0])
        .p(12, &[n(0.0, 9.0), 1.0, 2.0])
        .p(14, &[n(0.0, 9.0), 2.0, 0.0])
        .p(15, &[400.0, n(1.0, 290.0), 0.0]);
    d.g(146, n(0.0, 9.0)).p(13, &[n(0.0, 9.0), 2.0, 3.0]).p(16, &[1.0, 0.0, 0.0]).p(17, &[0.0, 1.0, 0.0]).g(76, 0).g(330, "1B");
    d.g(0, "RASTERVARIABLES").g(5, 230).g(330, "C").g(100, "AcDbRasterVariables").g(90, 0).g(70, 1).g(71, 0).g(72, 3);
    d.g(0, "WIPEOUTVARIABLES").g(5, 231).g(330, "C").g(100, "AcDbWipeoutVariables").g(70, 1);
    d.g(0, "SPATIAL_FILTER").g(5, 232).g(330, "C").g(100, "AcDbFilter").g(100, "AcDbSpatialFilter").g(70, 3);
    for _ in 0..3 {
        d.p(10, &[n(0.0, 9.0), n(0.0, 9.0)]);
    }
    d.p(210, &[0.0, 0.0, 1.0]).p(11, &[n(0.0, 9.0), 6.0, 7.0]).g(71, 1).g(72, 1).g(40, n(0.0, 9.0)).g(73, 1).g(41, n(0.0, 9.0));
    for _ in 0..24 {
        d.g(40, n(-9.0, 9.0));
    }
    let brightness = n(-90.0, 90.0).round();
    d.g(0, "VISUALSTYLE").g(5, 240).g(330, "C").g(100, "AcDbVisualStyle").g(2, "Dim").g(70, 11).g(71, 2).g(72, 2).g(73, 0).g(90, 0);
    d.g(74, 1).g(91, 4).g(40, 0.6).g(41, 30).g(63, 7).g(64, 7).g(65, 257).g(75, 1).g(42, n(0.5, 9.0)).g(92, 8).g(66, 7).g(43, 1);
    d.g(76, 1).g(77, 6).g(78, 2).g(67, 7).g(79, 5).g(170, 0).g(171, 0).g(290, 0).g(174, 0).g(175, 1).g(93, 1).g(44, brightness);
    d.g(173, 0).g(45, 0).g(291, 1);
    d.g(0, "ENDSEC").g(0, "EOF");
    d.0
}

fn write(dxf: &str) -> Vec<u8> {
    let bytes: Vec<u8> = dxf.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    common::to_dwg(&bytes)
}

fn groups(o: &Object) -> (&'static str, Groups) {
    let mut g = Groups::default();
    let kind = match &o.data {
        ObjectData::Dictionary(d) => {
            for (name, h) in &d.entries {
                g.s(3, name);
                g.s(350, &format!("{:X}", h.unwrap_or(0)));
            }
            "DICTIONARY"
        }
        ObjectData::Variable(v) => {
            g.s(1, v);
            "DICTIONARYVAR"
        }
        ObjectData::XRecord(values) => {
            for (code, v) in &values.groups {
                let code = i32::from(*code);
                match v {
                    XValue::Text(s) => g.s(code, s),
                    XValue::Real(r) => g.n(code, *r),
                    XValue::Point(p) => g.p(code, *p),
                    XValue::Int(n) => g.n(code, *n as f64),
                    XValue::Handle(h) if code == 330 => {
                        // After the owner's own 330.
                        g.s(330, &format!("{:X}", o.owner.unwrap()));
                        g.s(330, &format!("{h:X}"));
                    }
                    XValue::Handle(h) => g.s(code, &format!("{h:X}")),
                    XValue::Binary(b) => assert_eq!((code, b.as_slice()), (310, &[0x0A, 0xFF][..])),
                }
            }
            // The first 280 is the record's own, and not among its values.
            g.0.retain(|x| x.0 != 280);
            "XRECORD"
        }
        ObjectData::Placeholder => "ACDBPLACEHOLDER",
        ObjectData::Group(x) => {
            g.s(300, &x.description);
            g.b(70, x.unnamed);
            g.b(71, x.selectable);
            x.entities.iter().for_each(|h| g.s(340, &format!("{:X}", h.unwrap())));
            "GROUP"
        }
        ObjectData::MLineStyle(x) => {
            g.s(2, &x.name);
            g.s(3, &x.description);
            g.n(62, x.fill_color);
            g.n(51, x.angles[0].to_degrees());
            g.n(52, x.angles[1].to_degrees());
            g.n(71, x.lines.len() as f64);
            for l in &x.lines {
                g.n(49, l.offset);
                g.n(62, l.color);
                assert_eq!(l.linetype, 32767);
                assert_eq!(l.linetype_handle.is_some(), common::version() == "AC1032");
            }
            "MLINESTYLE"
        }
        ObjectData::Layout(l) => {
            let p = &l.plot;
            for (code, v) in [(2, &p.printer), (4, &p.paper_name), (7, &p.style_sheet)] {
                g.s(code, v);
            }
            // Later files have the view's handle instead, which the bridge leaves null.
            if common::version() == "AC1015" {
                g.s(6, &p.view);
            }
            g.s(1, &p.page_setup);
            g.s(1, &l.name);
            for (i, v) in p.margins.iter().chain(&p.paper).chain(&p.origin).chain(&p.window[0]).enumerate() {
                g.n(40 + i as i32, *v);
            }
            for (code, v) in [
                (140, p.window[1][0]),
                (141, p.window[1][1]),
                (142, p.scale[0]),
                (143, p.scale[1]),
                (147, p.scale_factor),
                (148, p.image_origin[0]),
                (149, p.image_origin[1]),
            ] {
                g.n(code, v);
            }
            for (code, v) in [(70, p.flags), (70, l.flags), (72, p.units), (73, p.rotation), (74, p.kind), (75, p.scale_type)] {
                g.n(code, v);
            }
            g.n(71, l.tab_order);
            g.p2(10, l.limits[0]);
            g.p2(11, l.limits[1]);
            // The bridge writes and reads these two the other way round from the specification's
            // order (the coordinate system's origin first), which this reader follows.
            g.p(12, l.ucs[0]);
            g.p(13, l.insertion_base);
            g.p(14, l.extents[0]);
            g.p(15, l.extents[1]);
            g.n(146, l.elevation);
            g.p(16, l.ucs[1]);
            g.p(17, l.ucs[2]);
            "LAYOUT"
        }
        ObjectData::ImageDefinition(x) => {
            g.s(1, &x.path);
            g.p2(10, x.size);
            g.p2(11, x.pixel);
            g.b(280, x.loaded);
            g.n(281, x.units);
            "IMAGEDEF"
        }
        ObjectData::SortOrder(x) => {
            for (entity, order) in &x.entries {
                g.s(331, &format!("{:X}", entity.unwrap()));
                assert!(*order != 0);
            }
            "SORTENTSTABLE"
        }
        ObjectData::RasterVariables(x) => {
            (70..73).zip(x).for_each(|(c, v)| g.n(c, *v));
            "RASTERVARIABLES"
        }
        ObjectData::WipeoutFrame(x) => {
            g.n(70, *x);
            "WIPEOUTVARIABLES"
        }
        ObjectData::SpatialFilter(x) => {
            g.n(70, x.boundary.len() as f64);
            x.boundary.iter().for_each(|p| g.p2(10, *p));
            g.p(210, x.normal);
            g.p(11, x.origin);
            g.b(71, x.shown);
            g.b(72, x.front.is_some());
            g.b(73, x.back.is_some());
            g.n(41, x.back.unwrap());
            x.front.iter().chain(&x.inverse_block).chain(&x.clip).for_each(|v| g.n(40, *v));
            "SPATIAL_FILTER"
        }
        ObjectData::Scale(x) => {
            g.s(300, &x.name);
            g.n(140, x.paper);
            g.n(141, x.drawing);
            g.b(290, x.unit);
            "SCALE"
        }
        ObjectData::Record(x) => {
            for (code, v) in &x.groups {
                let code = i32::from(*code);
                match v {
                    XValue::Text(s) => g.s(code, s),
                    XValue::Real(r) => g.n(code, *r),
                    XValue::Int(n) => g.n(code, *n as f64),
                    v => panic!("{code} {v:?}"),
                }
            }
            x.kind
        }
        ObjectData::PlotSettings(..) | ObjectData::Proxy(_) => panic!("not in this drawing"),
    };
    (kind, g)
}

#[test]
fn every_object() {
    common::each_version(|| {
        let mut rng = Rng(0xD1);
        for round in 0..12 {
            let dxf = drawing(&mut rng);
            let dwg = write(&dxf);
            let d = forja_dwg::read(&dwg).unwrap();
            assert!(d.damaged.is_empty() && d.orphans.is_empty(), "{:?}", d.damaged);
            // Only the tables' control objects are left out.
            assert!(d.skipped.keys().all(|k| (48..=70).contains(k)), "{:?}", d.skipped);
            // The bridge adds entries to the source's dictionaries, so those are checked by name below.
            let source = oracle::section(dxf.as_bytes(), "OBJECTS");
            let theirs = oracle::section(&nodalia_dwg::dwg_to_dxf(&dwg).unwrap(), "OBJECTS");
            let mut seen = 0;
            for (what, records) in [("source", &source), ("bridge", &theirs)] {
                for (kind, tags) in records {
                    let o = &d.objects[&handle_of(tags).unwrap()];
                    let (ours, g) = groups(o);
                    assert_eq!(ours, kind);
                    // From 2010 on a visual style says more of each value than the source has, and
                    // its true colours have the closest index in the bridge's DXF.
                    let more = kind == "VISUALSTYLE" && common::version() > "AC1021";
                    if more || (what == "source" && kind == "DICTIONARY") {
                        continue;
                    }
                    let tags: &[Tag] = tags;
                    check(&format!("round {round}, {kind} {:X}, {what}", o.handle), &g, tags);
                    seen += 1;
                }
            }
            assert!(seen > 20, "{seen}");
            let root = d.named_objects().unwrap();
            let layouts = d.dictionary(root.get("acad_layout").unwrap()).unwrap();
            let ObjectData::Layout(plan) = &d.objects[&layouts.get("Plan").unwrap()].data else { panic!() };
            assert!(d.blocks[&plan.block.unwrap()].name.eq_ignore_ascii_case("*Paper_Space"));
            let ObjectData::XRecord(note) = &d.objects[&root.get("Año").unwrap()].data else { panic!() };
            assert!(note.groups.contains(&(280, XValue::Int(9))) && note.groups.contains(&(330, XValue::Handle(0x100))));
            let ObjectData::SortOrder(order) = &d.objects[&0x211].data else { panic!() };
            assert_eq!(order.entries, [(Some(0x100), 0x101), (Some(0x101), 0x100)]);
            assert_eq!(order.block, Some(0x1F));
        }
    });
}

#[test]
fn damaged_tables_and_objects_with_good_checksums_never_panic() {
    common::each_version(|| {
        let dwg = write(&drawing(&mut Rng(0xE1)));
        common::damage_with_good_checksums(&dwg, 20_000, |d, len| {
            let values: usize = d
                .objects
                .values()
                .map(|o| match &o.data {
                    ObjectData::Dictionary(x) => x.entries.len(),
                    ObjectData::XRecord(x) => x.groups.len(),
                    ObjectData::Group(x) => x.entities.len(),
                    ObjectData::SortOrder(x) => x.entries.len(),
                    ObjectData::MLineStyle(x) => x.lines.len(),
                    ObjectData::SpatialFilter(x) => x.boundary.len(),
                    _ => 1,
                })
                .sum();
            assert!(values <= len * 8, "{values} values from {len} bytes");
        });
    });
}

#[test]
fn damaged_header_variables_leave_the_drawing_readable() {
    common::each_version(|| {
        let dwg = write(&drawing(&mut Rng(0xE2)));
        let contents = forja_dwg::file::Contents::parse(&dwg).unwrap();
        let mut rng = Rng(0xE3);
        let mut short = 0;
        for _ in 0..4_000 {
            let mut bad = contents.clone();
            let variables = bad.variables.to_mut();
            for _ in 0..1 + rng.next() % 6 {
                let i = (rng.next() as usize) % variables.len();
                variables[i] = rng.next() as u8;
            }
            let d = forja_dwg::read_contents(&bad);
            assert!(d.entities.len() >= 4);
            short += usize::from(d.header_error.is_some());
        }
        assert!(short > 0);
    });
}
