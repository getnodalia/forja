// SPDX-License-Identifier: MIT OR Apache-2.0
//! Independent DXF transfers. Do not assign a remote drawing name as a local path.
use forja_engine::cmd::file::{base64_decode, base64_encode};
use serde_json::{Value, json};

use crate::CadApp;

fn drawing(report: &Value) -> Result<Vec<u8>, String> {
    if let Some(lost) = report.get("notSaved") {
        return Err(format!("DXF · {lost}"));
    }
    report["data"].as_str().and_then(base64_decode).ok_or_else(|| "DXF".to_string())
}

pub(crate) fn picker(app: &mut CadApp, ui: &mut egui::Ui) {
    let lang = app.language();
    let opened = nodalia_cloud_ui::copies::open_copy(ui, "forja", lang, "dxf", |name, bytes| {
        if let Some(error) = CadApp::open_size_error(name, bytes.len() as u64) {
            return Err(error);
        }
        let report = app.run("open", json!({"data": base64_encode(bytes), "name": name}))?;
        app.opened(Ok(report));
        Ok(())
    });
    if !opened && !app.session.docs.is_empty() {
        nodalia_cloud_ui::copies::save_copy(ui, "forja", lang, "dxf", |_| {
            drawing(&app.run("document.bytes", json!({"format": "dxf"}))?)
        });
    }
}

#[test]
fn cloud_copy_refuses_known_loss_and_missing_data() {
    let data = base64_encode(b"cad");
    assert!(drawing(&json!({"notSaved": {"3DSOLID": 1}, "data": data})).is_err());
    assert!(drawing(&json!({})).is_err());
    assert_eq!(drawing(&json!({"data": data})), Ok(b"cad".to_vec()));
}
