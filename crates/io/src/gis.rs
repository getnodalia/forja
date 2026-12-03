// SPDX-License-Identifier: MIT OR Apache-2.0
//! GIS files → Drawing: GeoJSON (RFC 7946) and the ESRI Shapefile `.shp` (published technical
//! description, July 1998).
//!
//! Points become POINT entities, lines and polygon rings LWPOLYLINEs (3D POLYLINEs when the
//! file carries elevations), on the layers `Points`, `Lines` and `Polygons`. Coordinates are
//! kept as the file gives them: no projection is applied, so a WGS84 file stays in degrees (a read
//! note says so when the numbers look like degrees). Everything read from the file is bounded: element and vertex counts are
//! capped, offsets are checked and a damaged record ends the read with an error that names it.

use forja_doc::{Common, Drawing, EntityKind, LwPolyline, Point, Polyline3d, Space};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::Value;

use crate::{IoError, Result};

/// Entities per file.
const MAX_ENTITIES: usize = 2_000_000;
/// Vertices per file, over all entities.
const MAX_VERTICES: usize = 20_000_000;

/// The layers geometry lands on.
const POINTS: &str = "Points";
const LINES: &str = "Lines";
const POLYGONS: &str = "Polygons";

/// Collects geometry under the file's limits.
struct Sink {
    drawing: Drawing,
    entities: usize,
    vertices: usize,
    /// Elevations dropped because a polyline of a shape type with them was too short or flat.
    skipped: usize,
    /// The largest coordinate magnitudes seen: degrees stay within 180 and 90.
    reach: (f64, f64),
}

impl Sink {
    fn new() -> Self {
        Sink { drawing: Drawing::new_metric(), entities: 0, vertices: 0, skipped: 0, reach: (0.0, 0.0) }
    }

    fn reached(&mut self, pts: &[Vec3]) {
        for p in pts {
            self.reach = (self.reach.0.max(p.x.abs()), self.reach.1.max(p.y.abs()));
        }
    }

    fn charge(&mut self, vertices: usize, what: &str) -> Result<()> {
        self.entities += 1;
        self.vertices = self.vertices.saturating_add(vertices);
        if self.entities > MAX_ENTITIES || self.vertices > MAX_VERTICES {
            return Err(IoError::Format(format!("{what}: more geometry than Forja reads from one file")));
        }
        Ok(())
    }

    fn add(&mut self, layer: &str, kind: EntityKind) -> Result<()> {
        let common = Common { layer: layer.into(), ..Common::default() };
        self.drawing.add(&Space::Model, common, kind).map(|_| ()).map_err(|e| IoError::Format(e.to_string()))
    }

    fn point(&mut self, what: &str, p: Vec3) -> Result<()> {
        self.charge(1, what)?;
        self.reached(&[p]);
        self.add(POINTS, EntityKind::Point(Point { p, angle: 0.0 }))
    }

    /// A run of vertices: 3D when any of them has an elevation.
    fn run(&mut self, what: &str, pts: &[Vec3], closed: bool) -> Result<()> {
        let layer = if closed { POLYGONS } else { LINES };
        // A ring repeats its first vertex at the end; the closed flag says the same.
        let pts = if closed && pts.len() > 2 && pts.first() == pts.last() { &pts[..pts.len() - 1] } else { pts };
        if pts.len() < 2 {
            self.skipped += 1;
            return Ok(());
        }
        self.charge(pts.len(), what)?;
        self.reached(pts);
        if pts.iter().any(|p| p.z != 0.0) {
            self.add(layer, EntityKind::Polyline3d(Polyline3d { points: pts.to_vec(), closed }))
        } else {
            let vertices = pts.iter().map(|p| PolyVertex::new(Vec2::new(p.x, p.y))).collect();
            self.add(layer, EntityKind::LwPolyline(LwPolyline { vertices, closed, const_width: 0.0, elevation: 0.0, plinegen: false }))
        }
    }

    fn finish(mut self, what: &str, tail: Option<String>) -> Drawing {
        if self.entities == 0 {
            self.drawing.read_notes.push(format!("{what}: the file holds no geometry Forja reads"));
        }
        if self.skipped > 0 {
            self.drawing.read_notes.push(format!("{what}: {} lines or rings with fewer than two points were left out", self.skipped));
        }
        self.drawing.read_notes.extend(tail);
        self.drawing
    }
}

// ---------------------------------------------------------------- GeoJSON

/// Read a GeoJSON document: a geometry, a `Feature`, a `FeatureCollection` or a
/// `GeometryCollection`.
pub fn read_geojson(bytes: &[u8]) -> Result<Drawing> {
    let text = std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
        .map_err(|_| IoError::Format("GeoJSON: the file isn't UTF-8 text".into()))?;
    let root: Value = serde_json::from_str(text).map_err(|e| IoError::Format(format!("GeoJSON: {e}")))?;
    let mut sink = Sink::new();
    let mut left_out = 0usize;
    geojson_value(&mut sink, &root, &mut left_out, 0)?;
    let mut notes = Vec::new();
    if sink.reach.0 <= 180.0 && sink.reach.1 <= 90.0 && sink.entities > 0 {
        notes.push("GeoJSON: the coordinates look like longitude and latitude in degrees; they are kept as given, with no projection".to_string());
    }
    if left_out > 0 {
        notes.push(format!("GeoJSON: {left_out} geometries had coordinates Forja couldn't read and were left out"));
    }
    let mut d = sink.finish("GeoJSON", None);
    d.read_notes.extend(notes);
    Ok(d)
}

fn geojson_value(sink: &mut Sink, v: &Value, left_out: &mut usize, depth: usize) -> Result<()> {
    if depth > 16 {
        return Err(IoError::Format("GeoJSON: collections nested more than 16 levels deep".into()));
    }
    let Some(kind) = v.get("type").and_then(Value::as_str) else {
        *left_out += 1;
        return Ok(());
    };
    match kind {
        "FeatureCollection" => {
            for f in v.get("features").and_then(Value::as_array).into_iter().flatten() {
                geojson_value(sink, f, left_out, depth + 1)?;
            }
        }
        "Feature" => {
            if let Some(g) = v.get("geometry").filter(|g| !g.is_null()) {
                geojson_value(sink, g, left_out, depth + 1)?;
            }
        }
        "GeometryCollection" => {
            for g in v.get("geometries").and_then(Value::as_array).into_iter().flatten() {
                geojson_value(sink, g, left_out, depth + 1)?;
            }
        }
        "Point" | "MultiPoint" | "LineString" | "MultiLineString" | "Polygon" | "MultiPolygon" => {
            let coords = v.get("coordinates").unwrap_or(&Value::Null);
            if !geojson_geometry(sink, kind, coords)? {
                *left_out += 1;
            }
        }
        _ => *left_out += 1,
    }
    Ok(())
}

fn position(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|f| f.is_finite());
    Some(Vec3::new(n(0)?, n(1)?, n(2).unwrap_or(0.0)))
}

fn positions(v: &Value) -> Option<Vec<Vec3>> {
    v.as_array()?.iter().map(position).collect()
}

/// Add one geometry; `false` when its coordinates aren't what its type needs.
fn geojson_geometry(sink: &mut Sink, kind: &str, c: &Value) -> Result<bool> {
    let what = "GeoJSON";
    match kind {
        "Point" => match position(c) {
            Some(p) => sink.point(what, p)?,
            None => return Ok(false),
        },
        "MultiPoint" => match positions(c) {
            Some(ps) => ps.into_iter().try_for_each(|p| sink.point(what, p))?,
            None => return Ok(false),
        },
        "LineString" => match positions(c) {
            Some(ps) => sink.run(what, &ps, false)?,
            None => return Ok(false),
        },
        "MultiLineString" | "Polygon" => {
            let Some(rows) = c.as_array() else { return Ok(false) };
            let Some(parts) = rows.iter().map(positions).collect::<Option<Vec<_>>>() else { return Ok(false) };
            for p in parts {
                sink.run(what, &p, kind == "Polygon")?;
            }
        }
        _ => {
            let Some(polys) = c.as_array() else { return Ok(false) };
            for poly in polys {
                let Some(rows) = poly.as_array() else { return Ok(false) };
                let Some(parts) = rows.iter().map(positions).collect::<Option<Vec<_>>>() else { return Ok(false) };
                for p in parts {
                    sink.run(what, &p, true)?;
                }
            }
        }
    }
    Ok(true)
}

// -------------------------------------------------------------- Shapefile

/// A reader over a byte slice that never indexes past its end.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn i32_le(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f64_le(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    /// A count that must fit in what is left, `size` bytes each.
    fn count(&mut self, size: usize) -> Option<usize> {
        let n = usize::try_from(self.i32_le()?).ok()?;
        (n.checked_mul(size)? <= self.bytes.len().saturating_sub(self.at)).then_some(n)
    }
}

fn be_i32(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// Read an ESRI Shapefile (`.shp`). The attribute table (`.dbf`) and the projection (`.prj`) are
/// separate files and are not read.
pub fn read_shapefile(bytes: &[u8]) -> Result<Drawing> {
    let bad = |m: &str| IoError::Format(format!("Shapefile: {m}"));
    if bytes.len() < 100 || be_i32(bytes, 0) != Some(9994) {
        return Err(bad("this isn't a .shp file (its first four bytes aren't 9994)"));
    }
    let mut sink = Sink::new();
    let mut at = 100usize;
    let mut unsupported = 0usize;
    let mut record = 0usize;
    while at + 8 <= bytes.len() {
        record += 1;
        let words =
            be_i32(bytes, at + 4).and_then(|w| usize::try_from(w).ok()).ok_or_else(|| bad(&format!("record {record} has a negative length")))?;
        let start = at + 8;
        let end = words.checked_mul(2).and_then(|n| start.checked_add(n)).filter(|e| *e <= bytes.len());
        let Some(end) = end else { return Err(bad(&format!("record {record} runs past the end of the file"))) };
        let mut c = Cursor { bytes: &bytes[..end], at: start };
        match shape(&mut sink, &mut c, &mut unsupported) {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e),
            None => return Err(bad(&format!("record {record} is damaged"))),
        }
        at = end;
    }
    let tail = (unsupported > 0).then(|| format!("Shapefile: {unsupported} shapes of types Forja doesn't read (multipatch) were left out"));
    Ok(sink.finish("Shapefile", tail))
}

/// One record's shape. `None` when the bytes are too short for what the record says.
fn shape(sink: &mut Sink, c: &mut Cursor<'_>, unsupported: &mut usize) -> Option<Result<()>> {
    let kind = c.i32_le()?;
    let what = "Shapefile";
    // Point-like: 1 Point, 11 PointZ, 21 PointM; poly: 3/13/23 PolyLine, 5/15/25 Polygon;
    // multipoint: 8/18/28.
    match kind {
        0 => Some(Ok(())),
        1 | 11 | 21 => {
            let (x, y) = (c.f64_le()?, c.f64_le()?);
            let z = if kind == 11 { c.f64_le()? } else { 0.0 };
            Some(finite(x, y, z).map_or(Ok(()), |p| sink.point(what, p)))
        }
        8 | 18 | 28 => {
            c.skip(32)?;
            let n = c.count(16)?;
            let mut pts: Vec<(f64, f64)> = Vec::with_capacity(n);
            for _ in 0..n {
                pts.push((c.f64_le()?, c.f64_le()?));
            }
            let zs = if kind == 18 { z_values(c, n)? } else { vec![0.0; n] };
            for ((x, y), z) in pts.into_iter().zip(zs) {
                if let Some(Err(e)) = finite(x, y, z).map(|p| sink.point(what, p)) {
                    return Some(Err(e));
                }
            }
            Some(Ok(()))
        }
        3 | 13 | 23 | 5 | 15 | 25 => {
            c.skip(32)?;
            let parts = c.count(4)?;
            let n = c.count(16)?;
            let mut starts = Vec::with_capacity(parts);
            for _ in 0..parts {
                starts.push(usize::try_from(c.i32_le()?).ok()?);
            }
            let mut pts: Vec<(f64, f64)> = Vec::with_capacity(n);
            for _ in 0..n {
                pts.push((c.f64_le()?, c.f64_le()?));
            }
            let zs = if matches!(kind, 13 | 15) { z_values(c, n)? } else { vec![0.0; n] };
            let closed = matches!(kind, 5 | 15 | 25);
            for (i, &s) in starts.iter().enumerate() {
                let e = starts.get(i + 1).copied().unwrap_or(n);
                if s > e || e > n {
                    return None;
                }
                let ring: Vec<Vec3> = (s..e).filter_map(|j| finite(pts.get(j)?.0, pts.get(j)?.1, zs.get(j).copied().unwrap_or(0.0))).collect();
                if let Err(err) = sink.run(what, &ring, closed) {
                    return Some(Err(err));
                }
            }
            Some(Ok(()))
        }
        _ => {
            *unsupported += 1;
            Some(Ok(()))
        }
    }
}

/// The Z range and values of a Z shape.
fn z_values(c: &mut Cursor<'_>, n: usize) -> Option<Vec<f64>> {
    c.skip(16)?;
    (0..n).map(|_| c.f64_le()).collect()
}

fn finite(x: f64, y: f64, z: f64) -> Option<Vec3> {
    // The format's "no data" marker is a value below -1e38.
    (x.is_finite() && y.is_finite() && z.is_finite() && z > -1e38).then(|| Vec3::new(x, y, z))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(d: &Drawing, layer: &str) -> usize {
        d.space(&Space::Model).into_iter().flat_map(|st| st.iter()).filter(|e| e.common.layer == layer).count()
    }

    #[test]
    fn geojson_features_become_points_lines_and_rings() {
        let src = br#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"n":1},"geometry":{"type":"Point","coordinates":[10,20]}},
            {"type":"Feature","properties":null,"geometry":{"type":"LineString","coordinates":[[0,0],[5,5],[9,1]]}},
            {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[0,0],[4,0],[4,4],[0,0]]]}},
            {"type":"Feature","properties":{},"geometry":{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]],[[[5,5],[6,5],[6,6],[5,5]]]]}},
            {"type":"Feature","properties":{},"geometry":null}]}"#;
        let d = read_geojson(src).unwrap();
        assert_eq!((count(&d, POINTS), count(&d, LINES), count(&d, POLYGONS)), (1, 1, 3));
        let ring = d.space(&Space::Model).into_iter().flat_map(|st| st.iter()).find_map(|e| match &e.kind {
            EntityKind::LwPolyline(p) if p.closed => Some(p.vertices.len()),
            _ => None,
        });
        assert_eq!(ring, Some(3), "the repeated closing vertex is dropped");
        assert!(d.read_notes.iter().any(|n| n.contains("degrees")), "small numbers could be degrees");
        let d = read_geojson(br#"{"type":"Point","coordinates":[440000,4470000]}"#).unwrap();
        assert!(d.read_notes.is_empty(), "projected metres aren't degrees: {:?}", d.read_notes);
        let d = read_geojson(br#"{"type":"Point","coordinates":[-3.7,40.4]}"#).unwrap();
        assert!(d.read_notes.iter().any(|n| n.contains("no projection")));
    }

    #[test]
    fn geojson_elevations_make_3d_polylines_and_bad_input_is_an_error_or_a_note() {
        let d = read_geojson(br#"{"type":"LineString","coordinates":[[0,0,5],[1,1,6]]}"#).unwrap();
        assert!(d.space(&Space::Model).into_iter().flat_map(|st| st.iter()).any(|e| matches!(e.kind, EntityKind::Polyline3d(_))));
        assert!(read_geojson(b"{ not json").is_err());
        let d = read_geojson(br#"{"type":"Point","coordinates":["a","b"]}"#).unwrap();
        assert!(d.read_notes.iter().any(|n| n.contains("couldn't read")));
        assert!(read_geojson(&[0xff, 0xfe, 0x00]).is_err());
        let deep = format!("{}{}", r#"{"type":"GeometryCollection","geometries":["#.repeat(40), "]}".repeat(40));
        assert!(read_geojson(deep.as_bytes()).is_err());
    }

    /// A `.shp` with `records` (content bytes each, starting at the shape type).
    fn shp(records: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0u8; 100];
        b[..4].copy_from_slice(&9994i32.to_be_bytes());
        b[28..32].copy_from_slice(&1000i32.to_le_bytes());
        for (i, r) in records.iter().enumerate() {
            b.extend((i as i32 + 1).to_be_bytes());
            b.extend(((r.len() / 2) as i32).to_be_bytes());
            b.extend(r);
        }
        b
    }

    fn poly(kind: i32, parts: &[i32], pts: &[(f64, f64)], z: Option<&[f64]>) -> Vec<u8> {
        let mut r = kind.to_le_bytes().to_vec();
        r.extend([0u8; 32]);
        r.extend((parts.len() as i32).to_le_bytes());
        r.extend((pts.len() as i32).to_le_bytes());
        parts.iter().for_each(|p| r.extend(p.to_le_bytes()));
        pts.iter().for_each(|(x, y)| {
            r.extend(x.to_le_bytes());
            r.extend(y.to_le_bytes());
        });
        if let Some(z) = z {
            r.extend([0u8; 16]);
            z.iter().for_each(|v| r.extend(v.to_le_bytes()));
        }
        r
    }

    #[test]
    fn shapefile_points_lines_and_polygon_rings() {
        let mut point = 1i32.to_le_bytes().to_vec();
        point.extend(3.0f64.to_le_bytes());
        point.extend(4.0f64.to_le_bytes());
        let line = poly(3, &[0], &[(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)], None);
        let polygon = poly(5, &[0, 4], &[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (0.0, 0.0), (1.0, 1.0), (2.0, 1.0), (2.0, 2.0), (1.0, 1.0)], None);
        let d = read_shapefile(&shp(&[point, line, polygon, 0i32.to_le_bytes().to_vec()])).unwrap();
        assert_eq!((count(&d, POINTS), count(&d, LINES), count(&d, POLYGONS)), (1, 1, 2));
    }

    #[test]
    fn shapefile_z_lines_are_3d_and_hostile_files_are_errors() {
        let line = poly(13, &[0], &[(0.0, 0.0), (1.0, 1.0)], Some(&[2.0, 3.0]));
        let d = read_shapefile(&shp(std::slice::from_ref(&line))).unwrap();
        assert!(
            d.space(&Space::Model)
                .into_iter()
                .flat_map(|st| st.iter())
                .any(|e| matches!(&e.kind, EntityKind::Polyline3d(p) if p.points.last().is_some_and(|q| q.z == 3.0)))
        );
        assert!(read_shapefile(b"short").is_err());
        // A record that claims more points than the file holds.
        let mut hostile = line.clone();
        hostile[40..44].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(read_shapefile(&shp(&[hostile])).is_err());
        // A record longer than the file, and a truncation at every length.
        let whole = shp(&[line]);
        for n in 0..whole.len() {
            let _ = read_shapefile(&whole[..n]);
        }
        let mut long = whole.clone();
        long[104..108].copy_from_slice(&i32::MAX.to_be_bytes());
        assert!(read_shapefile(&long).is_err());
    }
}
