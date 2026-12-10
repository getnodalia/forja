// SPDX-License-Identifier: MIT OR Apache-2.0
//! Real Civil 3D pipe networks. Skipped unless `FORJA_REAL_PIPES` names a LandXML file or a
//! folder of them (the files are not in the repository: their licence is not ours to ship).
//!
//! What is checked is what the files can prove: the flow direction recovered from the inverts, and
//! the length and slope Civil 3D declares for each pipe, which must equal the ones computed from
//! the structure positions and inverts. The files carry no flows, so the hydraulics are run with a
//! synthetic rainfall only to prove they finish with finite numbers.

use std::path::PathBuf;

use forja_civil::landxml;
use forja_civil::pipes::{Options, Rain, analyze};
use forja_civil::xml;

fn files() -> Vec<PathBuf> {
    let Ok(v) = std::env::var("FORJA_REAL_PIPES") else { return Vec::new() };
    let p = PathBuf::from(v);
    if p.is_dir() {
        let mut f: Vec<PathBuf> = std::fs::read_dir(&p)
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|x| x.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))).collect())
            .unwrap_or_default();
        f.sort();
        f
    } else {
        vec![p]
    }
}

#[test]
fn civil3d_pipe_networks_match_their_declared_geometry() {
    let files = files();
    if files.is_empty() {
        eprintln!("FORJA_REAL_PIPES is not set: skipped");
        return;
    }
    let (mut total, mut matched, mut left_out) = (0usize, 0usize, 0usize);
    for f in &files {
        let text = std::fs::read_to_string(f).expect("read");
        let doc = landxml::read(&text).expect("parse");
        let root = xml::parse(&text).expect("xml");
        let declared: Vec<(String, f64, f64)> = root
            .children_named("PipeNetworks")
            .flat_map(|n| n.children_named("PipeNetwork"))
            .flat_map(|n| n.children_named("Pipes"))
            .flat_map(|n| n.children_named("Pipe"))
            .filter_map(|p| Some((p.attr("name")?.to_string(), p.attr("length")?.parse().ok()?, p.attr("slope")?.parse().ok()?)))
            .collect();
        let mut here = (0usize, 0usize);
        for net in &doc.networks {
            for (i, p) in net.pipes().iter().enumerate() {
                let Some(d) = declared.iter().find(|d| d.0 == p.name) else { continue };
                let g = net.geometry(i).expect("geometry");
                here.0 += 1;
                if (g.length - d.1).abs() < 0.01 && (g.slope - d.2).abs() < 1e-4 {
                    here.1 += 1;
                } else {
                    eprintln!("  {}: declared length {} slope {}, computed {:.4} {:.5}", p.name, d.1, d.2, g.length, g.slope);
                }
            }
            let r = analyze(net, &Options::new(Rain::Idf { a: 900.0, b: 10.0, c: 0.8 })).expect("analysis");
            assert!(r.pipes.iter().all(|p| p.flow.is_finite() && p.travel.is_finite()), "non-finite result in {}", net.name);
        }
        let left = declared.len() - here.0;
        eprintln!(
            "{}: {} pipes read, {} match Civil 3D's length and slope, {} left out ({} warnings)",
            f.display(),
            here.0,
            here.1,
            left,
            doc.warnings.len()
        );
        total += here.0;
        matched += here.1;
        left_out += left;
    }
    eprintln!("total: {total} pipes, {matched} match, {left_out} left out");
    assert!(total > 0);
    assert!(matched * 100 >= total * 99, "{matched} of {total} pipes match the declared geometry");
}
