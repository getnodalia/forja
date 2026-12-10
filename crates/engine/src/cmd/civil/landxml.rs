// SPDX-License-Identifier: MIT OR Apache-2.0
//! LANDXMLIN and LANDXMLOUT: LandXML 1.2 files through the civil engine.

use forja_civil::landxml::{self, AlignmentEntry, CgPoint, LandXml, Surface};
use forja_doc::{EntityKind, Face3d, Point};
use forja_geom::Vec3;
use serde_json::{Value, json};

use super::align::{all_alignments, draw_alignment};
use super::{CommandSpec, Result, Session, add_on, bad, civil, layer_param, scan, tin_on_layer};
use crate::cmd::exchange::write_file;
use crate::cmd::file::{base64_decode, base64_encode};
use crate::cmd::str_param;

const POINT_LAYER: &str = "C-TOPO-PNTS";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("landxmlin", "Import LandXML...", run_in)
            .menu(&["Civil", "Import LandXML..."])
            .alias(&["landxml"])
            .params("{path | data: base64} → {points, surfaces, alignments, profiles, networks, pipes, warnings}: survey points become POINT objects on C-TOPO-PNTS, each TIN a set of 3D faces on layer C-TOPO-<name>, each alignment a polyline with its definition and profiles, each pipe network circles and lines on C-STRM-STRC and C-STRM-PIPE; what is not read is listed in `warnings`"),
        CommandSpec::new("landxmlout", "Export LandXML...", run_out)
            .menu(&["Civil", "Export LandXML..."])
            .params("{path? (else returns the XML as base64 `data`), surfaces?: [layer of 3D faces…] (default: every layer that has 3D faces), points?: bool (default true: every POINT object), units?: \"metric\"|\"imperial\"} → {path | data, points, surfaces, alignments}")
            .noundo(),
    ]
}

fn read_input(p: &Value) -> Result<String> {
    let bytes = if let Some(path) = str_param(p, "path") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::capped_read::read_capped(std::path::Path::new(path), crate::cmd::file::MAX_DRAWING_BYTES)
                .map_err(|e| bad("landxmlin", format!("{path}: {e}")))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(bad("landxmlin", "paths are not available on the web; pass `data`"));
        }
    } else {
        let data = str_param(p, "data").ok_or_else(|| bad("landxmlin", "`path` or `data` (base64) is required"))?;
        base64_decode(data).ok_or_else(|| bad("landxmlin", "invalid base64"))?
    };
    String::from_utf8(bytes).map_err(|_| bad("landxmlin", "the file is not UTF-8 text"))
}

/// A layer name made from a surface's name.
fn surface_layer(name: &str, only: bool) -> String {
    if only {
        return super::SURFACE_LAYER.to_string();
    }
    let clean: String = name.chars().map(|c| if c.is_control() || "<>/\\\":;?*|=,`".contains(c) { '_' } else { c }).take(200).collect();
    format!("C-TOPO-{}", clean.trim())
}

fn run_in(s: &mut Session, p: &Value) -> Result<Value> {
    let doc = landxml::read(&read_input(p)?).map_err(|e| civil("landxmlin", e))?;
    for c in &doc.points {
        add_on(s, POINT_LAYER, EntityKind::Point(Point { p: c.p, angle: 0.0 }), Vec::new())?;
    }
    let only = doc.surfaces.len() == 1;
    for surf in &doc.surfaces {
        let layer = surface_layer(&surf.name, only);
        for i in 0..surf.tin.triangles.len() {
            let Some([a, b, c]) = surf.tin.corners(i) else { continue };
            add_on(s, &layer, EntityKind::Face3d(Face3d { corners: [a, b, c, c], hidden_edges: 0 }), Vec::new())?;
        }
    }
    let layer = layer_param("landxmlin", &json!({}), "layer", "C-ROAD-CNTR")?;
    let mut profiles = 0;
    for a in &doc.alignments {
        profiles += a.profiles.len();
        draw_alignment(s, &layer, &a.alignment, &a.profiles, 0.001)?;
    }
    let mut pipes = 0;
    for n in &doc.networks {
        pipes += super::pipes::draw_network(s, n)?.1;
    }
    Ok(json!({
        "networks": doc.networks.iter().map(|n| n.name.clone()).collect::<Vec<_>>(),
        "pipes": pipes,
        "points": doc.points.len(),
        "surfaces": doc.surfaces.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
        "alignments": doc.alignments.iter().map(|x| x.alignment.name.clone()).collect::<Vec<_>>(),
        "profiles": profiles,
        "units": doc.units.linear,
        "warnings": doc.warnings,
    }))
}

fn face_layers(s: &Session) -> Result<Vec<String>> {
    let mut layers: Vec<String> = scan(s, |_, l, k| matches!(k, EntityKind::Face3d(_)).then(|| l.to_string()))?;
    layers.sort();
    layers.dedup();
    Ok(layers)
}

fn run_out(s: &mut Session, p: &Value) -> Result<Value> {
    let layers: Vec<String> = match p.get("surfaces").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        None => face_layers(s)?,
    };
    let mut doc = LandXml::default();
    if str_param(p, "units") == Some("imperial") {
        doc.units = landxml::Units { metric: false, linear: "foot".into() };
    }
    for l in &layers {
        doc.surfaces.push(Surface { name: l.clone(), tin: tin_on_layer("landxmlout", s, l)? });
    }
    if p.get("points").and_then(Value::as_bool).unwrap_or(true) {
        let pts: Vec<Vec3> = scan(s, |_, _, k| if let EntityKind::Point(q) = k { Some(q.p) } else { None })?;
        doc.points = pts.into_iter().enumerate().map(|(i, v)| CgPoint { name: (i + 1).to_string(), description: String::new(), p: v }).collect();
    }
    for (_, a, pr) in all_alignments(s)? {
        doc.alignments.push(AlignmentEntry { alignment: a, profiles: pr });
    }
    for f in super::pipes::all_networks("landxmlout", s)? {
        doc.networks.push(f.net);
    }
    let (date, time) = utc_now();
    let xml = landxml::write(&doc, &date, &time);
    let counts = (doc.points.len(), doc.surfaces.len(), doc.alignments.len());
    match str_param(p, "path") {
        Some(path) => {
            write_file("landxmlout", path, xml.as_bytes())?;
            Ok(
                json!({ "path": path, "bytes": xml.len(), "points": counts.0, "surfaces": counts.1, "alignments": counts.2, "networks": doc.networks.len() }),
            )
        }
        None => Ok(
            json!({ "data": base64_encode(xml.as_bytes()), "bytes": xml.len(), "points": counts.0, "surfaces": counts.1, "alignments": counts.2, "networks": doc.networks.len() }),
        ),
    }
}

/// UTC date and time as `YYYY-MM-DD` and `HH:MM:SS` (the epoch where the clock is not available).
fn utc_now() -> (String, String) {
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    #[cfg(target_arch = "wasm32")]
    let secs = 0i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (format!("{y:04}-{m:02}-{d:02}"), format!("{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60))
}

#[cfg(test)]
mod tests {
    use super::utc_now;

    #[test]
    fn the_clock_formats_a_date() {
        let (d, t) = utc_now();
        assert_eq!(d.len(), 10);
        assert_eq!(t.len(), 8);
    }
}
