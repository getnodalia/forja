//! The templates Forja ships open as untitled drawings through NEW, save as DWG and DXF without
//! losing anything, and an unknown name is an error instead of a blank drawing.

use forja_engine::Session;
use forja_engine::templates::{BUILTIN, PREFIX};
use serde_json::json;

#[test]
fn new_from_every_builtin_opens_an_untitled_copy_with_its_layers() {
    for b in BUILTIN {
        let mut s = Session::empty();
        let before = s.docs.len();
        s.execute("new", &json!({ "template": format!("{PREFIX}{}", b.id) })).unwrap_or_else(|e| panic!("{}: {e}", b.id));
        assert_eq!(s.docs.len(), before + 1, "{} opens one drawing", b.id);
        let st = s.state().unwrap();
        assert!(st.path.is_none(), "{} opens untitled, so saving asks for a name", b.id);
        let d = s.doc().unwrap();
        assert!(d.layers.len() > 4, "{} keeps its layers", b.id);
        assert!(d.model.iter().count() > 10, "{} keeps its content", b.id);
    }
}

#[test]
fn an_unknown_builtin_is_an_error_not_a_blank_drawing() {
    let mut s = Session::empty();
    let before = s.docs.len();
    assert!(s.execute("new", &json!({ "template": "builtin:no-such-template" })).is_err());
    assert_eq!(s.docs.len(), before);
}

#[test]
fn builtins_survive_dxf_and_dwg_round_trips() {
    for b in BUILTIN {
        let d = (b.build)();
        let (layers, entities) = (d.layers.len(), d.model.iter().count());
        for name in ["t.dxf", "t.dwg"] {
            let bytes = forja_io::write(&d, name).unwrap_or_else(|e| panic!("{} as {name}: {e}", b.id));
            let back = forja_io::read(&bytes, name).unwrap_or_else(|e| panic!("{} as {name}: {e}", b.id));
            assert_eq!(back.layers.len(), layers, "{} {name}: layers", b.id);
            assert_eq!(back.model.iter().count(), entities, "{} {name}: entities", b.id);
        }
    }
}
