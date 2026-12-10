// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::budget::{Budget, Line, Measure, Surcharges};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// A small budget written the way the standard says: a root, a chapter, a unit of work made of
/// labour, a material and an auxiliary-means percentage.
const SAMPLE: &str = "~V||FIEBDC-3/2020\\15062024|Forja test|Base\\EUR|ANSI||2||||\r\n\
~K|-2\\-2\\-2\\-3\\-2\\-2\\-2\\-2\\EUR\\|0\\0\\0\\0\\21|-3\\-2\\\\-3\\-3\\\\-2\\-2\\-2\\-2\\-2\\-2\\-2\\-2\\EUR\\||\r\n\
~C|ROOT##||Obra|0\\||0|\r\n\
~D|ROOT##|CAP#\\1\\1\\|\r\n\
~C|CAP#||Albañilería|0\\||0|\r\n\
~D|CAP#|M2TAB\\1\\10\\|\r\n\
~C|M2TAB|m2|Tabique de ladrillo|0\\||EU|\r\n\
~T|M2TAB|Tabique de ladrillo hueco,\r\ntomado con mortero.|\r\n\
~D|M2TAB|MO1\\1\\0.5\\MAT1\\1\\2\\%AUX\\1\\0.02\\|\r\n\
~C|MO1|h|Oficial 1ª|20\\||1|\r\n\
~C|MAT1|u|Ladrillo|0.5\\||3|\r\n\
~C|%AUX|%|Medios auxiliares|1\\||0|\r\n\
~E|X|Entidad|Nombre|\r\n";

fn read(s: &str) -> Bc3 {
    let bytes: Vec<u8> = s.chars().map(|c| charset::Charset::Ansi.byte_of(c).unwrap_or(b'?')).collect();
    Bc3::read(&bytes).unwrap()
}

#[test]
fn a_decomposition_is_priced_from_its_lines_with_the_percentage_on_the_lines_before_it() {
    let b = read(SAMPLE);
    // 0.5 h x 20 + 2 x 0.5 = 11; 2 % of that is 0.22.
    assert!(close(b.price("M2TAB", 0).unwrap(), 11.22), "{:?}", b.price("M2TAB", 0));
    assert!(close(b.price("MO1", 0).unwrap(), 20.0));
}

#[test]
fn chapters_and_the_root_add_up_yield_times_price() {
    let b = read(SAMPLE);
    assert!(close(b.price("CAP", 0).unwrap(), 112.2));
    let s = b.summary(0).unwrap();
    assert!(close(s.pem, 112.2) && close(s.tax, 23.56) && close(s.total, 135.76), "{s:?}");
}

#[test]
fn the_price_list_leaves_out_chapters_and_percentages_and_says_when_the_file_disagrees() {
    let b = read(SAMPLE);
    let codes: Vec<String> = b.price_list(0).into_iter().map(|e| e.code).collect();
    assert_eq!(codes, ["M2TAB", "MO1", "MAT1"]);
    // The file declared 0 for the composite; the decomposition wins and the difference is reported.
    let d = b.disagreements(0);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].code, "M2TAB");
    assert_eq!(d[0].declared, Some(0.0));
}

#[test]
fn text_keeps_its_line_breaks_and_unused_records_are_counted() {
    let b = read(SAMPLE);
    assert!(b.concepts["M2TAB"].text.contains("hueco,\r\ntomado"), "{:?}", b.concepts["M2TAB"].text);
    assert_eq!(b.ignored.get(&'E'), Some(&1));
    assert!(b.concepts["CAP"].chapter);
    assert_eq!(b.root.as_deref(), Some("ROOT"));
    assert_eq!(b.coefficients.iva, 21.0);
}

#[test]
fn several_price_labels_pick_one_and_the_last_repeats() {
    let b = read("~V||FIEBDC-3/2020||Base\\EUR-2024\\EUR-2025|ANSI|\r\n~C|A|u|x|1.5\\2.5\\||3|\r\n~C|B|u|y|4\\||3|\r\n");
    assert_eq!(b.labels, ["EUR-2024", "EUR-2025"]);
    assert!(close(b.price("A", 1).unwrap(), 2.5));
    assert!(close(b.price("B", 1).unwrap(), 4.0));
}

#[test]
fn a_decomposition_that_loops_has_no_price_and_does_not_hang() {
    let b = read("~V||FIEBDC-3/2020||||\r\n~C|A|u|x|1\\||0|\r\n~C|B|u|y|1\\||0|\r\n~D|A|B\\1\\1\\|\r\n~D|B|A\\1\\1\\|\r\n");
    assert_eq!(b.price("A", 0), None);
    assert!(b.price_list(0).is_empty());
}

#[test]
fn a_file_that_is_not_fiebdc_is_refused_not_guessed() {
    assert!(Bc3::read(b"just text").is_err());
    assert!(Bc3::read(b"~V||x|\r\n").is_err(), "a file with no concepts");
}

#[test]
fn hostile_bytes_do_not_panic() {
    for bytes in [&b"~"[..], b"~C|", b"~C|\\\\|", b"~D||\\\\\\|", b"~K|||\\\\\\\\|\\|", b"~M|\\\\|", b"~~~~", &[0xff, 0xfe, b'~', b'C', b'|']] {
        let _ = Bc3::read(bytes);
    }
    let _ = Bc3::read(b"~C|A|u|x|NaN\\inf\\1e999||0|\r\n~D|A|A\\x\\y\\|\r\n");
}

fn budget() -> Budget {
    let line = |code: &str, desc: &str, m: Measure, q: f64, p: f64| Line {
        code: code.into(),
        description: desc.into(),
        measure: m,
        quantity: q,
        unit_price: p,
        amount: q * p,
        elements: 1,
    };
    let lines = vec![
        line("F-WALL", "Fábrica de ladrillo", Measure::Area, 37.5, 41.2),
        line("C 1/2", "Pilar | hormigón", Measure::Volume, 0.27, 310.0),
        line("UNUSED", "No quantity", Measure::Count, 0.0, 9.0),
    ];
    let subtotal: f64 = lines.iter().map(|l| l.amount).sum();
    let (overhead, profit) = (subtotal * 0.13, subtotal * 0.06);
    let before_tax = subtotal + overhead + profit;
    let tax = before_tax * 0.21;
    Budget { lines, subtotal, overhead, profit, before_tax, tax, total: before_tax + tax, unpriced: vec![] }
}

#[test]
fn a_written_budget_reads_back_to_the_same_total() {
    let b = budget();
    let w = write_budget(&b, "Casa Ñ", Surcharges { overhead: 13.0, profit: 6.0, tax: 21.0 }).unwrap();
    assert_eq!(w.items, 2, "the line with no quantity is not a unit of work");
    let back = Bc3::read(&w.bytes).unwrap();
    assert_eq!(back.info_type, Some(2));
    assert_eq!(back.header, "Casa Ñ");
    let s = back.summary(0).unwrap();
    assert!((s.pem - b.subtotal).abs() < 1e-5, "{s:?} vs {}", b.subtotal);
    assert!((s.total - b.total).abs() < 1e-4, "{s:?} vs {}", b.total);
    assert!(close(back.concepts["F-WALL"].prices[0], 41.2));
    assert_eq!(back.concepts["F-WALL"].unit, "m2");
}

#[test]
fn codes_that_the_format_cannot_hold_are_changed_and_reported() {
    let w = write_budget(&budget(), "t", Surcharges { overhead: 0.0, profit: 0.0, tax: 0.0 }).unwrap();
    assert_eq!(w.renamed, [("C 1/2".to_string(), "C_1_2".to_string())]);
    // The `|` in a description would split the record: it is replaced, not written.
    let back = Bc3::read(&w.bytes).unwrap();
    assert_eq!(back.concepts["C_1_2"].summary, "Pilar   hormigón");
}

#[test]
fn letters_outside_ansi_are_counted_not_lost_in_silence() {
    let mut b = budget();
    b.lines[0].description = "壁 wall".into();
    let w = write_budget(&b, "t", Surcharges { overhead: 0.0, profit: 0.0, tax: 0.0 }).unwrap();
    assert_eq!(w.replaced_chars, 1);
}

#[test]
fn an_empty_budget_writes_nothing() {
    let mut b = budget();
    b.lines.clear();
    assert!(write_budget(&b, "t", Surcharges { overhead: 0.0, profit: 0.0, tax: 0.0 }).is_err());
}

/// Read every `.bc3` in `$FORJA_BC3_CORPUS` (a folder of real files, kept out of the repository),
/// price it and report what came out: `cargo test -p forja-bim bc3_corpus -- --ignored --nocapture`.
#[test]
#[ignore = "needs FORJA_BC3_CORPUS, a folder of real .bc3 files"]
fn bc3_corpus() {
    let Ok(dir) = std::env::var("FORJA_BC3_CORPUS") else { panic!("set FORJA_BC3_CORPUS") };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("bc3")))
        .collect();
    files.sort();
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        let b = Bc3::read(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let list = b.price_list(0);
        let s = b.summary(0);
        eprintln!(
            "{name}: {} concepts, {} priced, {} disagree, ignored {:?}, pem {:?}, total {:?}, warnings {:?}",
            b.concepts.len(),
            list.len(),
            b.disagreements(0).len(),
            b.ignored,
            s.as_ref().map(|s| s.pem),
            s.as_ref().map(|s| s.total),
            b.warnings
        );
        for e in b.disagreements(0).iter().take(5) {
            eprintln!("  {} declared {:?} computed {}", e.code, e.declared, e.price);
        }
    }
}
