// SPDX-License-Identifier: MIT OR Apache-2.0
#![cfg(not(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))))]
//! Random drawings with every kind of entity, checked group by group against the DXF they were
//! written from and against what the existing bridge reads from the same file.
mod common;

use std::collections::BTreeMap;

use common::Rng;
use common::oracle::{self, Groups, V, attribute_groups, check, common_groups, entity_groups};
use forja_dwg::Drawing;
use forja_dwg::entity::*;
use nodalia_dxf::Tag;

type Record = (String, Vec<(i32, String)>);

struct Gen {
    rng: Rng,
    records: Vec<Record>,
}

const KINDS: [&str; 25] = [
    "LINE",
    "CIRCLE",
    "ARC",
    "POINT",
    "TEXT",
    "MTEXT",
    "ELLIPSE",
    "SPLINE",
    "FITSPLINE",
    "LWPOLYLINE",
    "POLYLINE2D",
    "POLYLINE3D",
    "PFACE",
    "MESH",
    "SOLID",
    "TRACE",
    "3DFACE",
    "RAY",
    "XLINE",
    "INSERT",
    "HATCH",
    "DIMENSION",
    "LEADER",
    "TOLERANCE",
    "HELIX",
];

impl Gen {
    fn below(&mut self, n: u64) -> u64 {
        self.rng.next() % n
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
    fn begin(&mut self, kind: &str, subclass: &str) {
        self.records.push((kind.into(), Vec::new()));
        self.s(100, "AcDbEntity");
        let layer = ["0", "Walls", "Doors"][self.below(3) as usize];
        self.s(8, layer);
        if self.one_in(3) {
            let l = ["DASHY", "ByBlock", "Continuous"][self.below(3) as usize];
            self.s(6, l);
        }
        if self.one_in(3) {
            let c = self.below(256);
            self.s(62, &c.to_string());
        }
        if common::version() != "AC1015" {
            if self.one_in(5) {
                let c = self.below(1 << 24);
                self.s(420, &c.to_string());
            }
            if self.one_in(5) {
                let t = [0, 1 << 24, (2 << 24) | 127, 2 << 24][self.below(4) as usize];
                self.s(440, &t.to_string());
            }
        }
        if self.one_in(4) {
            let v = self.rng.f(0.1, 9.0);
            self.n(48, v);
        }
        if self.one_in(6) {
            self.s(60, "1");
        }
        if self.one_in(4) {
            let w = [0, 13, 25, 100, 211, -2, -3][self.below(7) as usize];
            self.s(370, &w.to_string());
        }
        if !subclass.is_empty() {
            self.s(100, subclass);
        }
    }
    fn s(&mut self, code: i32, v: &str) {
        self.records.last_mut().unwrap().1.push((code, v.into()));
    }
    fn n(&mut self, code: i32, v: f64) {
        self.s(code, &v.to_string());
    }
    fn i(&mut self, code: i32, v: i64) {
        self.s(code, &v.to_string());
    }
    fn p(&mut self, code: i32, v: [f64; 3]) {
        for (i, x) in v.into_iter().enumerate() {
            self.n(code + 10 * i as i32, x);
        }
    }
    fn p2(&mut self, code: i32, v: [f64; 2]) {
        self.n(code, v[0]);
        self.n(code + 10, v[1]);
    }
    fn pt(&mut self) -> [f64; 3] {
        let z = if self.one_in(2) { 0.0 } else { self.rng.f(-50.0, 50.0) };
        [self.rng.f(-900.0, 900.0), self.rng.f(-900.0, 900.0), z]
    }
    fn pt2(&mut self) -> [f64; 2] {
        [self.rng.f(-900.0, 900.0), self.rng.f(-900.0, 900.0)]
    }
    fn pos(&mut self) -> f64 {
        self.rng.f(0.5, 90.0).max(0.25)
    }
    fn ext(&mut self) {
        let e = [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.6, 0.0, 0.8]][self.below(3) as usize];
        self.p(210, e);
    }
    fn thick(&mut self) {
        if self.one_in(3) {
            let v = self.pos();
            self.n(39, v);
        }
    }
    fn text(&mut self) -> String {
        ["Hello", "Línea ñ °", "a b  c", "%%c12", "{\\fArial;x}\\Py", "", "0"][self.below(7) as usize].into()
    }
    fn text_fields(&mut self, vertical: i32) {
        let p = self.pt();
        self.p(10, p);
        self.thick();
        let h = self.pos();
        self.n(40, h);
        let t = self.text();
        self.s(1, &t);
        let r = self.rng.f(0.0, 359.0);
        self.n(50, r);
        let w = self.pos();
        self.n(41, w);
        let o = self.rng.f(0.0, 80.0);
        self.n(51, o);
        if self.one_in(2) {
            self.s(7, "Notes");
        }
        let v = [0, 2, 4, 6][self.below(4) as usize];
        self.i(71, v);
        if self.one_in(2) {
            let h = self.below(3) as i64;
            self.i(72, h);
            let q = self.pt2();
            self.p(11, [q[0], q[1], p[2]]);
            let v = 1 + self.below(3) as i64;
            self.ext();
            self.i(vertical, v);
        } else {
            self.ext();
        }
    }
    fn entity(&mut self, kind: &str) {
        match kind {
            "LINE" | "RAY" | "XLINE" => {
                self.begin(kind, ["AcDbLine", "AcDbRay", "AcDbXline"][["LINE", "RAY", "XLINE"].iter().position(|k| *k == kind).unwrap()]);
                let (a, b) = (self.pt(), self.pt());
                self.p(10, a);
                if kind == "LINE" {
                    self.p(11, b);
                    self.thick();
                    self.ext();
                } else {
                    let l = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2]).sqrt();
                    self.p(11, if l > 0.0 { b.map(|x| x / l) } else { [1.0, 0.0, 0.0] });
                }
            }
            "CIRCLE" | "ARC" => {
                self.begin(kind, "AcDbCircle");
                self.thick();
                let (c, r) = (self.pt(), self.pos());
                self.p(10, c);
                self.n(40, r);
                self.ext();
                if kind == "ARC" {
                    self.s(100, "AcDbArc");
                    let (a, b) = (self.rng.f(0.0, 359.0), self.rng.f(0.0, 359.0));
                    self.n(50, a);
                    self.n(51, b);
                }
            }
            "POINT" => {
                self.begin(kind, "AcDbPoint");
                let p = self.pt();
                self.p(10, p);
                self.thick();
                self.ext();
            }
            "TEXT" => {
                self.begin(kind, "AcDbText");
                self.text_fields(73);
            }
            "MTEXT" => {
                self.begin(kind, "AcDbMText");
                let p = self.pt();
                self.p(10, p);
                let (h, w) = (self.pos(), self.pos());
                self.n(40, h);
                self.n(41, w);
                let a = 1 + self.below(9) as i64;
                self.i(71, a);
                let v = [1, 3, 5][self.below(3) as usize];
                self.i(72, v);
                let t = self.text();
                self.s(1, &t);
                self.s(7, "Notes");
                self.ext();
                let r = self.rng.f(0.0, 6.0);
                self.p(11, [r.cos(), r.sin(), 0.0]);
                let v = 1 + self.below(2) as i64;
                self.i(73, v);
                let f = self.rng.f(0.25, 4.0);
                self.n(44, f);
            }
            "ELLIPSE" => {
                self.begin(kind, "AcDbEllipse");
                let (c, m) = (self.pt(), self.pt());
                self.p(10, c);
                self.p(11, [m[0] + 1000.0, m[1], 0.0]);
                self.ext();
                let (r, a, b) = (self.rng.f(0.01, 1.0).clamp(0.01, 1.0), self.rng.f(0.0, 3.0), self.rng.f(3.0, 6.2));
                self.n(40, r);
                self.n(41, a);
                self.n(42, b);
            }
            "HELIX" => {
                self.curve(kind);
                self.s(100, "AcDbHelix");
                self.i(90, 29);
                self.i(91, 63);
                for c in 10..13 {
                    let p = self.pt();
                    self.p(c, p);
                }
                for c in 40..43 {
                    let v = self.pos();
                    self.n(c, v);
                }
                let (ccw, constraint) = (self.below(2) as i64, self.below(3) as i64);
                self.i(290, ccw);
                self.i(280, constraint);
            }
            "SPLINE" => self.curve(kind),
            "FITSPLINE" => {
                self.begin("SPLINE", "AcDbSpline");
                let n = 2 + self.below(6) as usize;
                self.i(70, 8);
                self.i(71, 3);
                self.i(72, 0);
                self.i(73, 0);
                self.i(74, n as i64);
                self.n(44, 1e-10);
                for _ in 0..n {
                    let p = self.pt();
                    self.p(11, p);
                }
            }
            "LWPOLYLINE" => {
                self.begin(kind, "AcDbPolyline");
                let n = 2 + self.below(8) as usize;
                self.i(90, n as i64);
                let f = [0, 1, 128, 129][self.below(4) as usize];
                self.i(70, f);
                let e = self.pt()[2];
                self.n(38, e);
                self.thick();
                let (wide, bulged) = (self.one_in(2), self.one_in(2));
                for _ in 0..n {
                    let p = self.pt2();
                    self.p2(10, p);
                    let (a, b) = if wide { (self.pos(), self.pos()) } else { (0.0, 0.0) };
                    self.n(40, a);
                    self.n(41, b);
                    let v = if bulged { self.rng.f(-2.0, 2.0) } else { 0.0 };
                    self.n(42, v);
                }
                self.ext();
            }
            "POLYLINE2D" | "POLYLINE3D" => self.polyline(kind == "POLYLINE2D"),
            "PFACE" => {
                self.begin("POLYLINE", "AcDbPolyFaceMesh");
                self.i(66, 1);
                self.p(10, [0.0; 3]);
                self.i(70, 64);
                let n = 4 + self.below(4) as usize;
                self.i(71, n as i64);
                self.i(72, 2);
                for _ in 0..n {
                    self.begin("VERTEX", "AcDbVertex");
                    self.s(100, "AcDbPolyFaceMeshVertex");
                    let p = self.pt();
                    self.p(10, p);
                    self.i(70, 192);
                }
                for face in [[1, 2, -3, 4], [1, -2, 3, 0]] {
                    self.begin("VERTEX", "AcDbFaceRecord");
                    self.p(10, [0.0; 3]);
                    self.i(70, 128);
                    for (i, v) in face.into_iter().enumerate() {
                        self.i(71 + i as i32, v);
                    }
                }
                self.records.push(("SEQEND".into(), vec![(8, "0".into())]));
            }
            "MESH" => {
                self.begin("POLYLINE", "AcDbPolygonMesh");
                self.i(66, 1);
                self.p(10, [0.0; 3]);
                let f = [16, 17, 48, 49][self.below(4) as usize];
                self.i(70, f);
                let (m, n) = (2 + self.below(3) as i64, 2 + self.below(3) as i64);
                self.i(71, m);
                self.i(72, n);
                for _ in 0..m * n {
                    self.begin("VERTEX", "AcDbVertex");
                    self.s(100, "AcDbPolygonMeshVertex");
                    let p = self.pt();
                    self.p(10, p);
                    self.i(70, 64);
                }
                self.records.push(("SEQEND".into(), vec![(8, "0".into())]));
            }
            "SOLID" | "TRACE" => {
                self.begin(kind, "AcDbTrace");
                let z = self.pt()[2];
                for i in 0..4 {
                    let p = self.pt2();
                    self.p(10 + i, [p[0], p[1], z]);
                }
                self.thick();
                self.ext();
            }
            "3DFACE" => {
                self.begin(kind, "AcDbFace");
                for i in 0..4 {
                    let p = self.pt();
                    self.p(10 + i, p);
                }
                let f = self.below(16) as i64;
                self.i(70, f);
            }
            "INSERT" => {
                let array = self.one_in(3);
                let attributes = !array && self.one_in(2);
                self.begin(kind, if array { "AcDbMInsertBlock" } else { "AcDbBlockReference" });
                if attributes {
                    self.i(66, 1);
                }
                self.s(2, "TagB");
                let p = self.pt();
                self.p(10, p);
                let s = match self.below(4) {
                    0 => [1.0; 3],
                    1 => [1.0, 2.5, -1.0],
                    2 => [self.pos(); 3],
                    _ => [-self.pos(), self.pos(), self.pos()],
                };
                for (c, v) in [(41, s[0]), (42, s[1]), (43, s[2])] {
                    self.n(c, v);
                }
                let r = self.rng.f(0.0, 359.0);
                self.n(50, r);
                if array {
                    let (c, r) = (1 + self.below(5) as i64, 2 + self.below(300) as i64);
                    self.i(70, c);
                    self.i(71, r);
                    let (a, b) = (self.pos(), self.pos());
                    self.n(44, a);
                    self.n(45, b);
                }
                self.ext();
                if attributes {
                    for i in 0..1 + self.below(4) {
                        self.begin("ATTRIB", "AcDbText");
                        self.text_fields(74);
                        self.s(100, "AcDbAttribute");
                        self.s(2, &format!("TAG{i}"));
                        let f = self.below(16) as i64;
                        self.i(70, f);
                    }
                    self.records.push(("SEQEND".into(), vec![(8, "0".into())]));
                }
            }
            "HATCH" => self.hatch(),
            "DIMENSION" => self.dimension(),
            "LEADER" => {
                self.begin(kind, "AcDbLeader");
                self.s(3, "Wide");
                let (a, s) = (self.below(2) as i64, self.below(2) as i64);
                self.i(71, a);
                self.i(72, s);
                self.i(73, 3);
                self.i(74, 1);
                self.i(75, 0);
                let (h, w) = (self.pos(), self.pos());
                self.n(40, h);
                self.n(41, w);
                let n = 2 + self.below(4) as usize;
                self.i(76, n as i64);
                for _ in 0..n {
                    let p = self.pt();
                    self.p(10, p);
                }
                self.ext();
                self.p(211, [0.6, 0.8, 0.0]);
                let (a, b) = (self.pt(), self.pt());
                self.p(212, a);
                self.p(213, b);
            }
            _ => {
                self.begin("TOLERANCE", "AcDbFcf");
                self.s(3, "Wide");
                let p = self.pt();
                self.p(10, p);
                let t = self.text();
                self.s(1, &t);
                self.ext();
                self.p(11, [0.6, 0.8, 0.0]);
            }
        }
    }
    fn curve(&mut self, kind: &str) {
        self.begin(kind, "AcDbSpline");
        let degree = 2 + self.below(3) as usize;
        let n = degree + 1 + self.below(6) as usize;
        let weighted = self.one_in(2);
        self.i(70, if weighted { 12 } else { 8 });
        self.i(71, degree as i64);
        self.i(72, (n + degree + 1) as i64);
        self.i(73, n as i64);
        self.i(74, 0);
        self.n(42, 1e-9);
        self.n(43, 1e-9);
        for k in 0..n + degree + 1 {
            self.n(40, (k.clamp(degree, n) - degree) as f64 * 0.75);
        }
        if weighted {
            for _ in 0..n {
                let w = self.pos();
                self.n(41, w);
            }
        }
        for _ in 0..n {
            let p = self.pt();
            self.p(10, p);
        }
    }
    fn polyline(&mut self, flat: bool) {
        self.begin("POLYLINE", if flat { "AcDb2dPolyline" } else { "AcDb3dPolyline" });
        self.i(66, 1);
        let z = if flat { self.pt()[2] } else { 0.0 };
        self.p(10, [0.0, 0.0, z]);
        let closed = self.below(2) as i64;
        self.i(70, closed + if flat { 0 } else { 8 });
        if flat {
            self.thick();
            self.ext();
        }
        for _ in 0..2 + self.below(9) {
            self.begin("VERTEX", "AcDbVertex");
            self.s(100, if flat { "AcDb2dVertex" } else { "AcDb3dPolylineVertex" });
            if flat {
                let p = self.pt2();
                self.p(10, [p[0], p[1], z]);
                let a = self.pos();
                let b = if self.one_in(2) { a } else { self.pos() };
                self.n(40, a);
                self.n(41, b);
                let v = self.rng.f(-2.0, 2.0);
                self.n(42, v);
                self.i(70, 0);
            } else {
                let p = self.pt();
                self.p(10, p);
                self.i(70, 32);
            }
        }
        self.records.push(("SEQEND".into(), vec![(8, "0".into())]));
    }
    fn hatch(&mut self) {
        self.begin("HATCH", "AcDbHatch");
        let z = self.pt()[2];
        self.p(10, [0.0, 0.0, z]);
        self.ext();
        let solid = self.one_in(2);
        self.s(2, if solid { "SOLID" } else { "ANSI31" });
        self.i(70, i64::from(solid));
        self.i(71, 0);
        let paths = 1 + self.below(3) as i64;
        self.i(91, paths);
        for _ in 0..paths {
            if self.one_in(2) {
                self.i(92, 3);
                let bulges = self.one_in(2);
                self.i(72, i64::from(bulges));
                self.i(73, 1);
                let n = 3 + self.below(5) as i64;
                self.i(93, n);
                for _ in 0..n {
                    let p = self.pt2();
                    self.p2(10, p);
                    if bulges {
                        // Never all zero: the bridge writes such a path without bulges.
                        let v = self.rng.f(0.1, 1.0).max(0.1) * if self.one_in(2) { -1.0 } else { 1.0 };
                        self.n(42, v);
                    }
                }
            } else {
                self.i(92, 1);
                let n = 1 + self.below(4) as i64;
                self.i(93, n);
                for _ in 0..n {
                    let kind = 1 + self.below(4) as i64;
                    self.i(72, kind);
                    let p = self.pt2();
                    match kind {
                        1 => {
                            self.p2(10, p);
                            let q = self.pt2();
                            self.p2(11, q);
                        }
                        2 | 3 => {
                            self.p2(10, p);
                            if kind == 3 {
                                let q = self.pt2();
                                self.p2(11, [q[0] + 1000.0, q[1]]);
                            }
                            let r = self.rng.f(0.1, 1.0).max(0.1);
                            self.n(40, r);
                            let (a, b) = (self.rng.f(0.0, 170.0), self.rng.f(180.0, 359.0));
                            self.n(50, a);
                            self.n(51, b);
                            let ccw = self.below(2) as i64;
                            self.i(73, ccw);
                        }
                        _ => {
                            let rational = self.one_in(2);
                            self.i(94, 3);
                            self.i(73, i64::from(rational));
                            self.i(74, 0);
                            self.i(95, 8);
                            self.i(96, 4);
                            for k in 0..8 {
                                self.n(40, f64::from(u8::from(k > 3)));
                            }
                            for _ in 0..4 {
                                let q = self.pt2();
                                self.p2(10, q);
                                if rational {
                                    let w = self.pos();
                                    self.n(42, w);
                                }
                            }
                            if !matches!(common::version(), "AC1015" | "AC1018" | "AC1021") {
                                let n = [0, 0, 3][self.below(3) as usize];
                                self.i(97, n);
                                for _ in 0..n {
                                    let q = self.pt2();
                                    self.p2(11, q);
                                }
                                if n > 0 {
                                    let (a, b) = (self.pt2(), self.pt2());
                                    self.p2(12, a);
                                    self.p2(13, b);
                                }
                            }
                        }
                    }
                }
            }
            self.i(97, 0);
        }
        let style = self.below(3) as i64;
        self.i(75, style);
        self.i(76, 1);
        if !solid {
            let (a, s) = (self.rng.f(0.0, 179.0), self.pos());
            self.n(52, a);
            self.n(41, s);
            self.i(77, 0);
            let lines = 1 + self.below(3) as i64;
            self.i(78, lines);
            for _ in 0..lines {
                let v = self.rng.f(0.0, 179.0);
                self.n(53, v);
                for c in 43..47 {
                    let v = self.rng.f(-3.0, 3.0);
                    self.n(c, v);
                }
                let n = self.below(4) as i64;
                self.i(79, n);
                for _ in 0..n {
                    let v = self.rng.f(-3.0, 3.0);
                    self.n(49, v);
                }
            }
        }
        let n = self.below(3) as i64;
        self.i(98, n);
        for _ in 0..n {
            let p = self.pt2();
            self.p2(10, p);
        }
    }
    fn dimension(&mut self) {
        self.begin("DIMENSION", "AcDbDimension");
        self.s(2, "*D1");
        let (a, z) = (self.pt(), self.pt()[2]);
        self.p(10, a);
        let t = self.pt2();
        self.p(11, [t[0], t[1], z]);
        let kind = self.below(7) as i64;
        let user = if self.one_in(2) { 128 } else { 0 };
        let x = if kind == 6 && self.one_in(2) { 64 } else { 0 };
        // Without the 32 real files have (the block is this dimension's own): the bridge drops it.
        self.i(70, kind + user + x);
        let v = 1 + self.below(9) as i64;
        self.i(71, v);
        let v = 1 + self.below(2) as i64;
        self.i(72, v);
        let v = self.rng.f(0.25, 4.0);
        self.n(41, v);
        let v = self.pos();
        self.n(42, v);
        let t = self.text();
        self.s(1, &t);
        let v = self.rng.f(0.0, 359.0);
        self.n(53, v);
        let v = self.rng.f(0.0, 359.0);
        self.n(51, v);
        self.ext();
        self.s(3, "Wide");
        let points: &[i32] = match kind {
            0 | 1 | 6 => &[13, 14],
            2 => &[13, 14, 15, 16],
            5 => &[13, 14, 15],
            _ => &[15],
        };
        self.s(
            100,
            [
                "AcDbAlignedDimension",
                "AcDbAlignedDimension",
                "AcDb2LineAngularDimension",
                "AcDbDiametricDimension",
                "AcDbRadialDimension",
                "AcDb3PointAngularDimension",
                "AcDbOrdinateDimension",
            ][kind as usize],
        );
        for c in points {
            // The 16 point is stored in the plane of the dimension, at the text's elevation.
            let p = if *c == 16 {
                let q = self.pt2();
                [q[0], q[1], z]
            } else {
                self.pt()
            };
            self.p(*c, p);
        }
        if matches!(kind, 3 | 4) {
            let v = self.pos();
            self.n(40, v);
        }
        if kind <= 1 {
            let v = self.rng.f(0.0, 90.0);
            self.n(52, v);
        }
        if kind == 0 {
            let v = self.rng.f(0.0, 359.0);
            self.n(50, v);
            self.s(100, "AcDbRotatedDimension");
        }
    }
}

const TABLES: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$DWGCODEPAGE\n3\nANSI_1252\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n\
0\nTABLE\n2\nLTYPE\n70\n1\n0\nLTYPE\n2\nDASHY\n70\n0\n3\nDashy\n72\n65\n73\n2\n40\n0.75\n49\n0.5\n74\n0\n49\n-0.25\n74\n0\n0\nENDTAB\n\
0\nTABLE\n2\nSTYLE\n70\n1\n0\nSTYLE\n2\nNotes\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n0\nENDTAB\n\
0\nTABLE\n2\nLAYER\n70\n3\n0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nLAYER\n2\nWalls\n70\n0\n62\n1\n6\nCONTINUOUS\n\
0\nLAYER\n2\nDoors\n70\n0\n62\n2\n6\nDASHY\n0\nENDTAB\n\
0\nTABLE\n2\nDIMSTYLE\n70\n1\n0\nDIMSTYLE\n2\nWide\n70\n0\n40\n2\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nTagB\n70\n2\n10\n0\n20\n0\n30\n0\n3\nTagB\n\
0\nATTDEF\n8\n0\n10\n1\n20\n2\n30\n0\n40\n2.5\n1\ndflt\n3\nPrompt?\n2\nTAG0\n70\n8\n0\nENDBLK\n8\n0\n\
0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n30\n0\n3\n*D1\n0\nENDBLK\n8\n0\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n";

fn write(records: &[Record]) -> Vec<u8> {
    let mut s = String::from(TABLES);
    for (kind, groups) in records {
        s.push_str(&format!("0\n{kind}\n"));
        for (c, v) in groups {
            s.push_str(&format!("{c}\n{v}\n"));
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    // The file is in Windows-1252, where these texts are the same as Latin-1.
    let dxf: Vec<u8> = s.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    common::to_dwg(&dxf)
}

fn generate(seed: u64, n: usize, kinds: &[&str]) -> Vec<Record> {
    let mut g = Gen { rng: Rng(seed | 1), records: Vec::new() };
    for i in 0..n {
        g.entity(kinds[i % kinds.len()]);
    }
    g.records
}

/// The records' groups as tags, with the subclass markers and the parts of other entities apart:
/// each entity with those that belong to it.
fn sources(records: &[Record]) -> Vec<(String, Vec<Tag>, Vec<Vec<Tag>>)> {
    let mut out: Vec<(String, Vec<Tag>, Vec<Vec<Tag>>)> = Vec::new();
    for (kind, groups) in records {
        let tags: Vec<Tag> = groups.iter().filter(|g| g.0 != 100).map(|(c, v)| Tag::s(*c, v.clone())).map(number).collect();
        match kind.as_str() {
            "SEQEND" => {}
            "VERTEX" | "ATTRIB" => out.last_mut().unwrap().2.push(tags),
            _ => out.push((kind.clone(), tags, Vec::new())),
        }
    }
    out
}

/// A tag whose text is a number also reads as one.
fn number(t: Tag) -> Tag {
    match (t.code, t.str().parse::<f64>()) {
        (1..=9, _) | (_, Err(_)) => t,
        (c, Ok(v)) => Tag::f(c, v),
    }
}

/// The groups of the parts an entity holds: vertices, faces and attributes.
fn part_groups(d: &Drawing, e: &Entity) -> Vec<Groups> {
    let vertex3d = |v: &Vertex3d| {
        let mut g = Groups::default();
        g.p(10, v.point);
        g.n(70, v.flags);
        g
    };
    match e {
        Entity::Insert(i) => i.attributes.iter().map(|a| attribute_groups(d, a)).collect(),
        Entity::Polyline2d(p) => p
            .vertices
            .iter()
            .map(|v| {
                let mut g = Groups::default();
                g.p(10, v.point);
                g.n(40, v.start_width);
                g.n(41, v.end_width);
                g.n(42, v.bulge);
                g.n(70, v.flags);
                g
            })
            .collect(),
        Entity::Polyline3d(p) => p.vertices.iter().map(vertex3d).collect(),
        Entity::PolygonMesh(p) => p.vertices.iter().map(vertex3d).collect(),
        Entity::PolyfaceMesh(p) => {
            let faces = p.faces.iter().map(|f| {
                let mut g = Groups::default();
                for (i, v) in f.iter().enumerate() {
                    g.d(71 + i as i32, *v as f64, 0.0);
                }
                g
            });
            p.vertices.iter().map(vertex3d).chain(faces).collect()
        }
        _ => Vec::new(),
    }
}

fn model_entities(d: &Drawing) -> Vec<&Entity> {
    d.entities.iter().filter(|e| e.common().owner.is_none()).collect()
}

fn check_against_source(d: &Drawing, records: &[Record], seed: u64) {
    let sources = sources(records);
    let entities = model_entities(d);
    let read: Vec<&str> = entities.iter().map(|e| entity_groups(d, e).0).collect();
    let written: Vec<&str> = sources.iter().map(|s| s.0.as_str()).collect();
    if let Some(i) = (0..read.len().max(written.len())).find(|i| read.get(*i) != written.get(*i)) {
        panic!("seed {seed}: entity {i} is {:?} and was written as {:?} (after {:?})", read.get(i), written.get(i), written.get(i.saturating_sub(1)));
    }
    for (n, (e, (kind, tags, parts))) in entities.iter().zip(&sources).enumerate() {
        let what = format!("seed {seed}, entity {n} ({kind}), source");
        let (ours, mut groups) = entity_groups(d, e);
        assert_eq!(ours, kind, "{what}");
        // The bridge writes the measurement of ordinate dimensions itself.
        if matches!(e, Entity::Dimension(Dimension { kind: DimensionKind::Ordinate { .. }, .. })) {
            groups.0.retain(|g| g.0 != 42);
        }
        without_leader_size(ours, &mut groups);
        check(&what, &common_groups(d, e.common()), tags);
        check(&what, &groups, tags);
        let mine = part_groups(d, e);
        assert_eq!(mine.len(), parts.len(), "{what}: parts");
        for (i, (mut g, p)) in mine.into_iter().zip(parts).enumerate() {
            // The bridge does not write the extrusion and thickness of attributes.
            g.0.retain(|g| !(kind == "INSERT" && matches!(g.0, 39 | 210 | 220 | 230)));
            check(&format!("{what}, part {i}"), &g, p);
        }
    }
}

/// Files since 2010 have no room for the size of a leader's annotation.
fn without_leader_size(kind: &str, groups: &mut Groups) {
    if kind == "LEADER" && !matches!(common::version(), "AC1015" | "AC1018" | "AC1021") {
        groups.0.retain(|g| !matches!(g.0, 40 | 41));
    }
}

fn check_against_bridge(d: &Drawing, dwg: &[u8], seed: u64) {
    let dxf = nodalia_dwg::dwg_to_dxf(dwg).unwrap();
    let mut records: BTreeMap<u64, (String, Vec<Tag>)> = BTreeMap::new();
    for section in ["BLOCKS", "ENTITIES"] {
        for (kind, tags) in oracle::section(&dxf, section) {
            if let Some(h) = oracle::handle_of(&tags) {
                records.insert(h, (kind, tags));
            }
        }
    }
    for e in &d.entities {
        let c = e.common();
        let (theirs, tags) = records.get(&c.handle).unwrap_or_else(|| panic!("seed {seed}: the bridge has no entity {:X}", c.handle));
        let what = format!("seed {seed}, handle {:X} ({theirs}), bridge", c.handle);
        // The bridge gives plane polylines as light ones.
        let light = lightened(e);
        let (ours, mut groups) = entity_groups(d, light.as_ref().unwrap_or(e));
        assert_eq!(ours, theirs, "{what}");
        if ours == "DIMENSION" {
            // The file has no height for this point: it is the text's, which the source confirms
            // and the bridge leaves at zero.
            groups.0.retain(|g| g.0 != 36);
        }
        without_leader_size(ours, &mut groups);
        check(&what, &common_groups(d, c), tags);
        check(&what, &groups, tags);
        if let Entity::Insert(i) = e {
            for a in &i.attributes {
                let (theirs, tags) = &records[&a.text.common.handle];
                let what = format!("seed {seed}, handle {:X} ({theirs}), bridge", a.text.common.handle);
                check(&what, &common_groups(d, &a.text.common), tags);
                check(&what, &attribute_groups(d, a), tags);
            }
        }
    }
}

fn lightened(e: &Entity) -> Option<Entity> {
    let Entity::Polyline2d(p) = e else { return None };
    Some(Entity::LwPolyline(LwPolyline {
        common: p.common.clone(),
        closed: p.flags & 1 != 0,
        continuous_linetype: p.flags & 128 != 0,
        constant_width: 0.0,
        elevation: p.elevation,
        thickness: p.thickness,
        extrusion: p.extrusion,
        vertices: p
            .vertices
            .iter()
            .map(|v| LwVertex { point: [v.point[0], v.point[1]], bulge: v.bulge, start_width: v.start_width, end_width: v.end_width })
            .collect(),
    }))
}

fn compare(kinds: &[&str], seeds: std::ops::Range<u64>, n: usize) {
    for seed in seeds {
        let records = generate(seed.wrapping_mul(0x9E37_79B9), n, kinds);
        let dwg = write(&records);
        let d = forja_dwg::read(&dwg).unwrap();
        assert!(d.damaged.is_empty() && d.orphans.is_empty() && d.header_error.is_none(), "{:?} {:?} {:?}", d.damaged, d.orphans, d.header_error);
        check_against_source(&d, &records, seed);
        check_against_bridge(&d, &dwg, seed);
    }
}

macro_rules! per_kind {
    ($($name:ident: $($kind:literal),+;)+) => {
        $(#[test]
        fn $name() {
            common::each_version(|| compare(&[$($kind),+], 1..7, 60));
        })+
    };
}

per_kind! {
    lines_circles_arcs_and_points: "LINE", "CIRCLE", "ARC", "POINT";
    rays_and_construction_lines: "RAY", "XLINE";
    text: "TEXT";
    mtext: "MTEXT";
    ellipses: "ELLIPSE";
    splines: "SPLINE";
    splines_through_points: "FITSPLINE";
    light_polylines: "LWPOLYLINE";
    plane_polylines: "POLYLINE2D";
    space_polylines: "POLYLINE3D";
    polyface_meshes: "PFACE";
    polygon_meshes: "MESH";
    solids_traces_and_faces: "SOLID", "TRACE", "3DFACE";
    inserts_arrays_and_attributes: "INSERT";
    hatches: "HATCH";
    dimensions: "DIMENSION";
    leaders_and_tolerances: "LEADER", "TOLERANCE";
    helixes: "HELIX";
}

#[test]
fn drawings_with_everything() {
    common::each_version(|| {
        compare(&KINDS, 20..32, 240);
    });
}

#[test]
fn damaged_objects_with_good_checksums_never_panic() {
    common::each_version(|| {
        let dwg = write(&generate(77, 96, &KINDS));
        common::damage_with_good_checksums(&dwg, 12_000, |d, len| {
            // What came out is bounded by what went in.
            let values: usize = d.entities.iter().map(size_of_entity).sum();
            assert!(values <= len * 8, "{values} values from {len} bytes");
        });
    });
}

fn size_of_entity(e: &Entity) -> usize {
    match e {
        Entity::LwPolyline(p) => p.vertices.len(),
        Entity::Spline(s) => s.knots.len() + s.control.len() + s.fit.len(),
        Entity::Leader(l) => l.vertices.len(),
        Entity::Hatch(h) => h.paths.len() + h.seeds.len() + h.lines.iter().map(|l| l.dashes.len()).sum::<usize>(),
        _ => 1,
    }
}

#[test]
fn every_truncation_of_a_full_drawing_is_an_error_or_a_drawing() {
    common::each_version(|| {
        let dwg = write(&generate(5, 48, &KINDS));
        for len in (0..dwg.len()).step_by(7) {
            let _ = forja_dwg::read(&dwg[..len]);
        }
    });
}

#[test]
fn a_wrong_value_would_be_noticed() {
    // The comparison itself: one changed number, one missing value.
    let mut g = Groups::default();
    g.n(40, 2.0);
    assert!(std::panic::catch_unwind(|| check("x", &g, &[Tag::f(40, 2.1)])).is_err());
    let mut g = Groups(vec![(40, V::N(2.0), None)]);
    assert!(std::panic::catch_unwind(|| check("x", &g, &[])).is_err());
    g.0.clear();
    check("x", &g, &[Tag::f(40, 1.0)]);
}
