// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::alignment::PiPoint;
use crate::tin::TinOptions;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2" date="2026-12-02" time="10:00:00">
  <Units><Metric linearUnit="meter" areaUnit="squareMeter" volumeUnit="cubicMeter"/></Units>
  <Project name="demo"/>
  <CgPoints>
    <CgPoint name="1" desc="BM">100.5 200.25 10</CgPoint>
    <CgPoint name="2">101 201 11</CgPoint>
  </CgPoints>
  <Surfaces>
    <Surface name="Ground">
      <Definition surfType="TIN">
        <Pnts><P id="a">0 0 10</P><P id="b">0 10 12</P><P id="c">10 0 14</P><P id="d">10 10 16</P></Pnts>
        <Faces><F>a b c</F><F n="1 2 0">c b d</F></Faces>
      </Definition>
    </Surface>
  </Surfaces>
  <Alignments>
    <Alignment name="Main" length="157.08" staStart="1000">
      <CoordGeom>
        <Line><Start>0 0</Start><End>0 100</End></Line>
        <Curve rot="cw" radius="50"><Start>0 100</Start><Center>-50 100</Center><End>-50 150</End></Curve>
        <Chain/>
      </CoordGeom>
      <Profile name="Main">
        <ProfAlign name="Design">
          <PVI>1000 100</PVI>
          <ParaCurve length="40">1100 105</ParaCurve>
          <PVI>1200 100</PVI>
        </ProfAlign>
      </Profile>
    </Alignment>
  </Alignments>
  <Roadways/>
</LandXML>"#;

#[test]
fn reads_points_surfaces_alignments_and_profiles() {
    let d = read(SAMPLE).unwrap();
    assert!(d.units.metric && d.units.linear == "meter");
    assert_eq!(d.points.len(), 2);
    // N E Z becomes x = E, y = N.
    assert_eq!((d.points[0].p.x, d.points[0].p.y, d.points[0].p.z), (200.25, 100.5, 10.0));
    assert_eq!(d.points[0].description, "BM");
    let t = &d.surfaces[0].tin;
    assert_eq!((t.points.len(), t.triangles.len()), (4, 2));
    assert!(close(t.elevation(forja_geom::Vec2::new(5.0, 5.0)).unwrap(), 13.0, 1e-9));
    let a = &d.alignments[0];
    assert_eq!(a.alignment.elements().len(), 2);
    assert!(close(a.alignment.start_station, 1000.0, 0.0));
    // A line of 100 north, then a clockwise quarter turn of radius 50.
    assert!(close(a.alignment.length(), 100.0 + 50.0 * std::f64::consts::FRAC_PI_2, 1e-9));
    let p = &a.profiles[0];
    assert!(close(p.elevation(1100.0).unwrap(), 104.5, 1e-9));
    assert!(d.warnings.iter().any(|w| w.contains("Chain")), "{:?}", d.warnings);
    assert!(d.warnings.iter().any(|w| w.contains("Roadways")));
}

#[test]
fn writing_then_reading_returns_the_same_model() {
    let pts: Vec<Vec3> = (0..6).flat_map(|i| (0..6).map(move |j| Vec3::new(i as f64 * 10.0, j as f64 * 10.0, (i * j) as f64))).collect();
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    let al = Alignment::from_pis(
        "Road & <Co>",
        500.0,
        &[
            PiPoint { p: Vec2::new(0.0, 0.0), radius: 0.0, spiral: 0.0 },
            PiPoint { p: Vec2::new(200.0, 0.0), radius: 100.0, spiral: 40.0 },
            PiPoint { p: Vec2::new(200.0, 150.0), radius: 0.0, spiral: 0.0 },
        ],
    )
    .unwrap();
    let pr = Profile::new(
        "Rasante",
        vec![
            Pvi { station: 500.0, elevation: 10.0, curve: VCurve::None },
            Pvi { station: 600.0, elevation: 14.0, curve: VCurve::Parabola { length: 60.0 } },
            Pvi { station: 700.0, elevation: 12.0, curve: VCurve::Circular { radius: 2500.0 } },
            Pvi { station: 800.0, elevation: 12.0, curve: VCurve::None },
        ],
    )
    .unwrap();
    let doc = LandXml {
        units: Units { metric: false, linear: "USSurveyFoot".into() },
        points: vec![CgPoint { name: "P<1>".into(), description: "a \"b\"".into(), p: Vec3::new(1.5, 2.25, 3.0) }],
        surfaces: vec![Surface { name: "Terreno".into(), tin: tin.clone() }],
        alignments: vec![AlignmentEntry { alignment: al.clone(), profiles: vec![pr.clone()] }],
        networks: vec![],
        warnings: vec![],
    };
    let text = write(&doc, "2026-12-02", "12:00:00");
    let back = read(&text).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!(back.units, doc.units);
    assert_eq!(back.points, doc.points);
    let bt = &back.surfaces[0].tin;
    assert_eq!((bt.points.len(), bt.triangles.len()), (tin.points.len(), tin.triangles.len()));
    assert!(close(bt.area_3d(), tin.area_3d(), 1e-3));
    let ba = &back.alignments[0];
    assert_eq!(ba.alignment.name, "Road & <Co>");
    assert!(close(ba.alignment.length(), al.length(), 1e-3), "{} vs {}", ba.alignment.length(), al.length());
    assert_eq!(ba.alignment.elements().len(), al.elements().len());
    for k in 1..10 {
        let s = 500.0 + al.length() * k as f64 / 10.0;
        let (p, q) = (al.frame(s).unwrap().point, ba.alignment.frame(s).unwrap().point);
        assert!(p.near(q, 5e-3), "station {s}: {p:?} vs {q:?}");
    }
    let bp = &ba.profiles[0];
    for s in [500.0, 560.0, 600.0, 680.0, 700.0, 750.0, 800.0] {
        assert!(close(bp.elevation(s).unwrap(), pr.elevation(s).unwrap(), 1e-5), "station {s}");
    }
}

#[test]
fn what_is_wrong_is_reported_with_where() {
    let wrap = |body: &str| format!("<LandXML version=\"1.2\">{body}</LandXML>");
    let bad = [
        "<Foo/>".to_string(),
        wrap("<CgPoints><CgPoint name=\"1\">1 2</CgPoint></CgPoints>"),
        wrap("<CgPoints><CgPoint name=\"1\">1 x 3</CgPoint></CgPoints>"),
        wrap("<CgPoints><CgPoint name=\"1\">1 NaN 3</CgPoint></CgPoints>"),
        wrap(
            "<Surfaces><Surface name=\"s\"><Definition surfType=\"TIN\"><Pnts><P id=\"1\">0 0 0</P></Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface></Surfaces>",
        ),
        wrap(
            "<Surfaces><Surface name=\"s\"><Definition surfType=\"TIN\"><Pnts><P id=\"1\">0 0 0</P><P id=\"1\">0 1 0</P></Pnts><Faces/></Definition></Surface></Surfaces>",
        ),
        wrap("<Alignments><Alignment name=\"a\" staStart=\"x\"><CoordGeom/></Alignment></Alignments>"),
        wrap(
            "<Alignments><Alignment name=\"a\"><CoordGeom><Curve radius=\"5\"><Start>0 0</Start><Center>0 5</Center><End>5 5</End></Curve></CoordGeom></Alignment></Alignments>",
        ),
        wrap(
            "<Alignments><Alignment name=\"a\"><CoordGeom><Line><Start>0 0</Start><End>0 10</End></Line><Line><Start>5 5</Start><End>9 9</End></Line></CoordGeom></Alignment></Alignments>",
        ),
        wrap("<Alignments><Alignment name=\"a\"><CoordGeom><Line><Start>0 0</Start></Line></CoordGeom></Alignment></Alignments>"),
        wrap(
            "<Alignments><Alignment name=\"a\"><CoordGeom><Line><Start>0 0</Start><End>0 10</End></Line></CoordGeom><Profile name=\"p\"><ProfAlign name=\"q\"><PVI>10 5</PVI></ProfAlign></Profile></Alignment></Alignments>",
        ),
    ];
    for b in &bad {
        let e = read(b).unwrap_err();
        assert!(!e.to_string().is_empty(), "{b}");
    }
}

#[test]
fn unsupported_content_is_warned_not_dropped_silently() {
    let d = read(
        "<LandXML><Surfaces><Surface name=\"g\"><Definition surfType=\"GRID\"/></Surface></Surfaces><Alignments><Alignment name=\"a\"><Profile name=\"x\"/></Alignment></Alignments></LandXML>",
    )
    .unwrap();
    assert!(d.surfaces.is_empty() && d.alignments.is_empty());
    assert!(d.warnings.len() >= 2, "{:?}", d.warnings);
}

#[test]
fn spirals_are_read_with_their_curvature_and_sign() {
    let src = "<LandXML><Alignments><Alignment name=\"s\"><CoordGeom>\
        <Spiral length=\"40\" radiusStart=\"INF\" radiusEnd=\"200\" rot=\"ccw\"><Start>0 0</Start><PI>20 0</PI><End>40 1</End></Spiral>\
        </CoordGeom></Alignment></Alignments></LandXML>";
    let d = read(src).unwrap();
    match &d.alignments[0].alignment.elements()[0] {
        Element::Spiral { k0, k1, length, heading, .. } => {
            assert_eq!(*k0, 0.0);
            assert!(close(*k1, 0.005, 1e-12));
            assert_eq!(*length, 40.0);
            // Start N 0 to PI N 20 (same E) is straight north, which is +y.
            assert!(close(*heading, std::f64::consts::FRAC_PI_2, 1e-9));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn numbers_are_written_without_noise() {
    assert_eq!(num(1.0), "1");
    assert_eq!(num(-0.0), "0");
    assert_eq!(num(0.1 + 0.2), "0.3");
    assert_eq!(num(123.456_789_123), "123.456789");
}
