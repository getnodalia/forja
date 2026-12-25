// SPDX-License-Identifier: MIT OR Apache-2.0

//! A link stored in a document must not turn into a network path once its `.` and `..` are
//! resolved.

#[test]
fn links_that_fold_into_a_network_path_are_refused() {
    let document = std::env::temp_dir().join("document");
    for link in [
        r"\a\..\??\UNC\192.0.2.1\share\x",
        r"\.\??\UNC\192.0.2.1\share\x",
        "/./??/UNC/192.0.2.1/share/x",
    ] {
        assert!(nodalia_docpath::resolve_absolute(link, Some(&document)).is_err(), "{link}");
    }
}
