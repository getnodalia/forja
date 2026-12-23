use std::collections::BTreeSet;

use super::*;
use crate::{CadApp, Services};
use forja_engine::Session;
use serde_json::json;

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split('{').skip(1).filter_map(|s| s.split_once('}').map(|(key, _)| key)).collect()
}

/// Languages with a catalog (every one but English).
fn translated() -> impl Iterator<Item = &'static Language> {
    LANGUAGES.iter().filter(|l| !l.source.is_empty())
}

#[test]
fn catalog_is_valid_and_preserves_placeholders_and_ellipses() {
    for language in &LANGUAGES {
        let (catalog, errors) = parse(language.source);
        assert!(errors.is_empty(), "{}: {errors:?}", language.code);
        for ((context, key), value) in catalog {
            assert!(["", "menu", "@plural"].contains(&context), "unknown context: {context}");
            let forms: Vec<_> = if context == "@plural" { value.split('|').collect() } else { vec![value] };
            if context == "@plural" {
                assert_eq!(forms.len(), language.plural_forms, "{}: {key}", language.code);
            }
            for form in forms {
                assert_eq!(placeholders(key), placeholders(form), "{key}");
                for suffix in ["...", "…"] {
                    assert_eq!(key.ends_with(suffix), form.ends_with(suffix), "{key}");
                }
            }
        }
        assert_eq!(tr(language.code, "a future untranslated label"), "a future untranslated label");
    }
    let (parsed, errors) = parse("broken\n\tOpen\tВідкрити\n\tOpen\tВідкрити\n\tEmpty\t\n");
    assert_eq!(parsed.len(), 1);
    assert_eq!(errors.len(), 3);
    assert_eq!(tr("unknown", "Open"), "Open");
}

/// A prompt with options is translated without its own "or": the command line adds the
/// translated " or [" before the options ("Select polyline or [Multiple]").
#[test]
fn prompts_with_options_leave_or_to_the_command_line() {
    assert_eq!(format!("{}{}", tr("de", "Select polyline"), tr("de", " or [")), "Wählen Sie eine Polylinie oder [");
    assert_eq!(format!("{}{}", tr("ko", "Specify helix height"), tr("ko", " or [")), "나선 높이 지정 또는 [");
    assert_eq!(format!("{}{}", tr("zh", "Enter delta length"), tr("zh", " or [")), "输入增量长度 或 [");
    assert_eq!(format!("{}{}", tr("vi", "Select polyline"), tr("vi", " or [")), "Chọn polyline hoặc [");
    assert_eq!(format!("{}{}", tr("vi", "Specify base radius"), tr("vi", " or [")), "Chỉ định bán kính đáy hoặc [");
}

/// What each language shows in English for now. Missing translations never fail a build:
/// `cargo xtask i18n`, a step of `cargo xtask ci`, runs this to print the list.
#[test]
#[ignore = "a report, printed by `cargo xtask i18n`"]
fn translation_gaps() {
    for language in translated() {
        let mut missing: BTreeSet<String> = missing_commands_menus_tools_and_snap_labels(language.code).into_iter().collect();
        missing.extend(missing_marked_ui_literals(language.code));
        if missing.is_empty() {
            println!("{}: nothing missing", language.code);
            continue;
        }
        println!("{}: {} strings fall back to English", language.code, missing.len());
        for source in &missing {
            println!("  {source}");
        }
    }
}

fn missing_commands_menus_tools_and_snap_labels(language: &str) -> Vec<String> {
    let catalog = catalog(language).unwrap();
    let mut sources = BTreeSet::new();
    sources.extend(crate::menus::MENUS.iter().copied());
    // File ▸ Open Recent is built at run time, not from a command's menu path.
    sources.extend([crate::menus::OPEN_RECENT, crate::menus::CLEAR_RECENT]);
    for c in forja_engine::command_specs() {
        sources.insert(c.label);
        sources.extend(c.menu.iter().copied());
    }
    for (_, label, path, _) in crate::menus::UI_COMMANDS {
        sources.insert(*label);
        sources.extend(path.iter().copied());
    }
    for groups in [crate::palettes::DRAFTING, crate::palettes::MODELING] {
        for (name, large, small) in groups {
            sources.insert(*name);
            sources.extend(large.iter().chain(*small).map(|(_, _, label)| *label));
        }
    }
    sources.extend(forja_engine::snap::mode::ALL.iter().map(|(_, name)| *name));
    sources.into_iter().filter(|s| !s.is_empty() && !catalog.contains_key(&("", *s))).map(str::to_string).collect()
}

fn missing_marked_ui_literals(language: &str) -> BTreeSet<String> {
    let catalog = catalog(language).unwrap();
    let modules = [
        "xrefs",
        "block_authoring",
        "blocks_palette",
        "canvas",
        "chrome",
        "cmdline",
        "dialogs",
        "hatchdlg",
        "home",
        "aliasdlg",
        "keys",
        "mtext_editor",
        "layers",
        "bedit",
        "palettes",
        "parametric",
        "quick",
        "vpscale",
        "options/dialog",
        "finddlg",
        "textdlg",
    ];
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for module in modules {
        files.push(src.join(format!("{module}.rs")));
        module_files(&src.join(module), &mut files);
    }
    let mut missing = BTreeSet::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for marker in ["crate::tl!(", "crate::tf!("] {
            for rest in source.split(marker).skip(1) {
                // These macros require a quoted literal. Use JSON's string decoding for escapes.
                let rest = rest.trim_start();
                let mut escape = false;
                let end = rest
                    .char_indices()
                    .skip(1)
                    .find_map(|(i, c)| {
                        if escape {
                            escape = false;
                            None
                        } else if c == '\\' {
                            escape = true;
                            None
                        } else if c == '"' {
                            Some(i + 1)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                let key: String = serde_json::from_str(&rest[..end]).unwrap();
                // Coordinate axes, glyph buttons and product names are not translated.
                if !["X", "Y", "B", "Forja"].contains(&key.as_str()) && !catalog.contains_key(&("", key.as_str())) {
                    missing.insert(key);
                }
            }
        }
    }
    missing
}

/// Every `.rs` file under `dir`, at any depth, so code split into submodules stays scanned.
fn module_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    if !std::fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.file_type().is_dir()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // `file_type` doesn't follow links, so a symlink (a directory alias or a file) is skipped,
    // not walked again as a new subtree.
    // An unreadable entry must fail the scan, not silently shrink the translation report.
    let mut paths: Vec<_> = entries
        .map(|e| {
            let e = e.expect("read module directory entry");
            let kind = e.file_type().expect("read module entry type");
            (e.path(), kind)
        })
        .collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in paths {
        if kind.is_dir() {
            module_files(&path, files);
        } else if kind.is_file() && path.extension().is_some_and(|x| x == "rs") {
            files.push(path);
        }
    }
}

fn assert_primary_locale_aliases() {
    for tag in ["uk", "uk-UA", "uk_UA.UTF-8", "UK-ua", " uk-UA ", "uk_UA@euro"] {
        assert_eq!(locale_language(tag), Some("uk"), "{tag}");
    }
    for tag in ["de", "de-DE", "de_DE.UTF-8", "DE-at", "de-CH"] {
        assert_eq!(locale_language(tag), Some("de"), "{tag}");
    }
    for (tag, code) in [("ru", "ru"), ("ru-RU", "ru"), ("ru_RU.UTF-8", "ru"), ("fr", "fr"), ("fr-FR", "fr"), ("fr_CA.UTF-8", "fr")] {
        assert_eq!(locale_language(tag), Some(code), "{tag}");
    }

    for tag in ["ua", "ukulele", "xx-XX", "", "garbage", "💙"] {
        assert_eq!(locale_language(tag), None, "{tag}");
    }
    assert_eq!(locale_language("pl-PL"), Some("pl"));
    assert_eq!(Preference::Auto.resolve(&["pl-PL".into(), "pt-BR".into()]), "pl");
    assert_eq!(Preference::Auto.resolve(&["fr-FR".into(), "pt-BR".into()]), "fr");
}

fn assert_portuguese_and_spanish_aliases() {
    for tag in ["pt", "pt-BR", "pt_BR.UTF-8", "PT-br", "pt-PT"] {
        assert_eq!(locale_language(tag), Some("pt-BR"), "{tag}");
    }

    for tag in ["es", "es-ES", "es_MX.UTF-8", "ES-ar"] {
        assert_eq!(locale_language(tag), Some("es"), "{tag}");
    }
}

fn assert_additional_locale_aliases() {
    for (code, tags) in [
        ("cs", &["cs", "cs-CZ", "cs_CZ.UTF-8", "CS-cz", " cs-CZ ", "cs_CZ@euro"][..]),
        ("it", &["it", "it-IT", "it_IT.UTF-8", "IT-ch", " it-CH ", "it_IT@euro"]),
        ("ko", &["ko", "ko-KR", "ko_KR.UTF-8", "KO-kr", " ko-KR ", "ko_KR@euro"]),
        ("sv", &["sv", "sv-SE", "sv_SE.UTF-8", "SV-se", " sv-SE ", "sv-FI"]),
        ("hu", &["hu", "hu-HU", "hu_HU.UTF-8", "HU-hu", " hu-HU "]),
        ("tr", &["tr", "tr-TR", "tr_TR.UTF-8", "TR-tr", " tr-TR ", "tr-CY"]),
        ("bs", &["bs", "bs-BA", "bs_BA.UTF-8", "BS-ba", " bs-BA ", "bs-Latn-BA"]),
        ("vi", &["vi", "vi-VN", "vi_VN.UTF-8", "VI-vn", " vi-VN "]),
        ("el", &["el", "el-GR", "el_GR.UTF-8", "EL-cy"]),
        ("ka", &["ka", "ka-GE", "ka_GE.UTF-8", "KA-ge", " ka-GE "]),
        ("zh", &["zh", "zh-CN", "zh_CN.UTF-8", "ZH-cn", "zh-SG", "zh-Hans", "zh-Hans-CN", " zh-CN ", "zh@x"]),
        ("zh-TW", &["zh-TW", "zh_TW.UTF-8", "ZH-tw", "zh-HK", "zh-MO", "zh-Hant", "zh-Hant-TW", "zh_Hant_HK", " zh-TW "]),
        ("bg", &["bg", "bg-BG", "bg_BG.UTF-8", "BG-bg", " bg-BG "]),
        ("da", &["da", "da-DK", "da_DK.UTF-8", "DA-dk", " da-DK "]),
        ("fi", &["fi", "fi-FI", "fi_FI.UTF-8", "FI-fi", " fi-FI "]),
        // `iw` is the legacy code older Java and Android runtimes still report for Hebrew.
        ("he", &["he", "he-IL", "he_IL.UTF-8", "HE-il", "iw", "iw-IL", "iw_IL.UTF-8"]),
        // `in` is the legacy code for Indonesian.
        ("id", &["id", "id-ID", "id_ID.UTF-8", "ID-id", "in", "in-ID", "in_ID.UTF-8"]),
        ("ja", &["ja", "ja-JP", "ja_JP.UTF-8", "JA-jp", " ja-JP ", "ja_JP@euro"]),
        // Any Norwegian is Bokmål: `no` is the macro language, `nn` Nynorsk (no catalog of its own).
        ("nb", &["nb", "nb-NO", "nb_NO.UTF-8", "no", "no-NO", "no_NO.UTF-8", "nn", "nn-NO", "nn_NO.UTF-8"]),
        ("nl", &["nl", "nl-NL", "nl_NL.UTF-8", "NL-be", "nl-BE", " nl-NL "]),
        ("ro", &["ro", "ro-RO", "ro_RO.UTF-8", "RO-ro", "ro-MD", " ro-RO "]),
        // The one Serbian catalog is Cyrillic, so Latin-script locales get it too.
        ("sr", &["sr", "sr-RS", "sr_RS.UTF-8", "sr-Cyrl", "sr-Cyrl-RS", "sr-Latn", "sr-Latn-RS", "sr_ME", "SR-rs"]),
    ] {
        for tag in tags {
            assert_eq!(locale_language(tag), Some(code), "{tag}");
        }
    }
}

fn assert_unrecognized_locale_tags() {
    // Look-alike codes, three-letter codes and endonyms pick nothing: `se` is Northern Sami.
    let look_alikes = ["ua", "ukulele", "th-TH", "", "garbage", "💙", "ptolemy", "cz", "csharp", "csomething", "italic"];
    let others = ["kr", "korean", "kotlin", "se", "swe", "svenska", "hun", "magyar", "tur", "türkçe", "elvish", "kat", "geo", "kab", "kartuli"];
    // Country codes that are not languages, three-letter codes and endonyms of the newer languages.
    let newer = ["jp", "jpn", "日本語", "dk", "nld", "dutch", "nederlands", "heb", "iwrite", "ind", "indonesia", "nob", "nor", "norsk"];
    let newer = newer.into_iter().chain(["rom", "ron", "srb", "fin", "suomi", "bgr", "dan", "thai"]);
    let others = others.into_iter().chain(newer);
    for tag in look_alikes.into_iter().chain(others) {
        assert_eq!(locale_language(tag), None, "{tag}");
    }
}

fn assert_auto_locale_precedence() {
    assert_eq!(Preference::Auto.resolve(&["th-TH".into(), "pt-BR".into()]), "pt-BR");
    assert_eq!(Preference::Auto.resolve(&["pl-PL".into(), "pt-BR".into()]), "pl");
    assert_eq!(Preference::Auto.resolve(&["fr-FR".into(), "pt-BR".into()]), "fr");
    assert_eq!(Preference::Auto.resolve(&["es-ES".into(), "pt-BR".into()]), "es");
    let locales = vec!["th-TH".into(), "uk-UA".into(), "en-US".into()];
    assert_eq!(Preference::Auto.resolve(&locales), "uk");
    assert_eq!(Preference::English.resolve(&locales), "en");
    assert_eq!(Preference::Auto.resolve(&["en-US".into(), "uk-UA".into()]), "en");
    assert_eq!(Preference::Auto.resolve(&[]), "en");
}

fn assert_saved_preference_restoration(preference: Preference) {
    assert_eq!(Preference::restore(Some(preference.code())), preference);
    let saved = serde_json::to_string(&preference).unwrap();
    assert_eq!(saved, format!("\"{}\"", preference.code()));
    assert_eq!(serde_json::from_str::<Preference>(&saved).unwrap(), preference);
    assert_eq!(serde_json::from_value::<Preference>(json!(preference.code())).unwrap(), preference);
}

fn assert_preference_resolution(preference: Preference) {
    if preference == Preference::Auto {
        return;
    }
    assert_eq!(Preference::parse(preference.code()), Some(preference));
    // A chosen language wins over the system's; Auto takes the first system language there is.
    assert_eq!(preference.resolve(&["uk-UA".into()]), preference.code());
    if preference != Preference::English {
        assert_eq!(Preference::Auto.resolve(&["th-TH".into(), preference.code().into(), "en-US".into()]), preference.code());
    }
}

fn assert_saved_preference_persistence(preference: Preference) {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.interface_language = preference;
    let mut restored = CadApp::new(Session::new(), Services::default());
    restored.load_prefs(&app.prefs_json());
    assert_eq!(restored.ui.interface_language, preference);
    restored.load_prefs(r#"{"interfaceLanguage":"klingon"}"#);
    assert_eq!(restored.ui.interface_language, preference);
}

#[test]
fn locale_and_saved_preference_resolution() {
    assert_primary_locale_aliases();
    assert_eq!(locale_language("pl-PL"), Some("pl"));
    assert_eq!(Preference::parse("pl"), Some(Preference::Polish));
    assert_portuguese_and_spanish_aliases();
    assert_additional_locale_aliases();
    assert_unrecognized_locale_tags();
    assert_auto_locale_precedence();
    assert_eq!(Preference::restore(None), Preference::Auto);
    assert_eq!(Preference::restore(Some("obsolete")), Preference::Auto);
    for preference in Preference::ALL {
        assert_saved_preference_restoration(preference);
        assert_preference_resolution(preference);
        assert_saved_preference_persistence(preference);
    }
    assert!(serde_json::from_str::<Preference>("\"unsupported\"").is_err());
    assert_eq!(serde_json::from_value::<crate::UiState>(json!({})).unwrap().interface_language, Preference::Auto);
}

#[test]
fn plural_rules_pick_the_cldr_form() {
    let uk = [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 101, 111, 114, u64::MAX].map(plural_uk);
    assert_eq!(uk, [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 0, 2, 2, 2]);
    assert_eq!([0, 1, 2, 5, 21, u64::MAX].map(plural_pt), [0, 0, 1, 1, 1, 1]);
    assert_eq!([0, 1, 2, 4, 5, 11, 21, 22, 25, u64::MAX].map(plural_cs), [2, 0, 1, 1, 2, 2, 2, 2, 2, 2]);
    for language in &LANGUAGES {
        for n in [0, 1, 2, 3, 5, 11, 21, 22, 101, 111, u64::MAX] {
            assert!((language.plural)(n) < language.plural_forms, "{}: {n}", language.code);
        }
    }
}

#[test]
fn counts_and_templates_follow_each_catalog_and_keep_inserted_text() {
    for language in &LANGUAGES {
        with_language(language.code, || {
            for (one, other) in [("{n} contributor", "{n} contributors"), ("{n} commit", "{n} commits")] {
                for n in [0, 1, 2, 3, 5, 11, 21, 22, 101, u64::MAX] {
                    let form =
                        catalog(language.code).and_then(|c| c.get(&("@plural", one))).and_then(|forms| forms.split('|').nth((language.plural)(n)));
                    let expected = form.unwrap_or(if n == 1 { one } else { other }).replace("{n}", &n.to_string());
                    assert_eq!(count(n, one, other), expected, "{}: {n}", language.code);
                }
            }
            // Inserted values are never looked up or substituted again.
            assert_eq!(format("Current: {color}", &[("color", "{n} Open".into())]), t("Current: {color}").replace("{color}", "{n} Open"));
            assert_eq!(format("{b}/{a}", &[("a", "А".into()), ("b", "Б".into())]), "Б/А");
        });
    }
    with_language("uk", || {
        let layers = t("Layers");
        with_language("en", || assert_eq!(t("Layers"), "Layers"));
        assert_eq!(t("Layers"), layers);
    });
    assert_eq!(t("Layers"), "Layers", "language must not leak out of a render scope");
    assert_eq!(count(2, "{n} contributor", "{n} contributors"), "2 contributors");
}

#[test]
fn the_wcs_pill_draws_its_arrow_instead_of_a_glyph_a_font_may_lack() {
    // #1541: "WCS ⌄" showed a box where the UI font had no "⌄"; the chevron is now drawn as
    // lines, so no catalog and no language paints the glyph.
    let ctx = egui::Context::default();
    let mut app = CadApp::new(Session::new(), Services::default());
    for language in &LANGUAGES {
        assert!(!language.source.contains('\u{2304}'), "{}.tsv still has the \u{2304} glyph", language.code);
        app.run("ui.language", json!({ "lang": language.code })).unwrap();
        app.logic(&ctx);
        let label = tr(app.language(), "WCS");
        let text = render(&mut app, &ctx);
        assert!(text.lines().any(|l| l == label), "{}: the pill reads {label}", language.code);
        assert!(!text.contains('\u{2304}'), "{}: no \u{2304} glyph is painted", language.code);
    }
}

fn painted_text(shapes: &[egui::epaint::ClippedShape]) -> String {
    fn collect(shape: &egui::Shape, text: &mut String) {
        match shape {
            egui::Shape::Text(s) => {
                text.push_str(s.galley.text());
                text.push('\n');
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, text);
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    for shape in shapes {
        collect(&shape.shape, &mut text);
    }
    text
}

fn render(app: &mut CadApp, ctx: &egui::Context) -> String {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))), ..Default::default() };
    // Windows fade in; a second pass makes their text visible without a time dependency.
    let mut text = String::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        text = painted_text(&output.shapes);
        output.textures_delta.clear();
    }
    text
}

/// The command line in the window draws a prompt's keywords itself; it puts the same words before
/// them as the engine's prompt text: " [" after a prompt for an option ("Enter an option [?/Make/…")
/// and after a question ("Fix any errors detected? [Yes/No]"), " or [" where the keywords are
/// offered besides what is asked ("Specify next point or [Undo]"), " or [" translated.
#[test]
fn the_command_line_says_or_before_keywords_as_the_prompt_does() {
    let ctx = egui::Context::default();
    for lang in ["en", "de"] {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.run("ui.language", json!({ "lang": lang })).unwrap();
        app.logic(&ctx);
        app.session.cmdline("-layer").unwrap();
        let text = render(&mut app, &ctx);
        let option = format!("\n{}\n [\n", tr(lang, "Enter an option"));
        assert!(text.contains(&option), "{lang}: {option:?} in {text:?}");
        app.session.cancel();
        app.session.cmdline("line").unwrap();
        app.session.cmdline("0,0").unwrap();
        let text = render(&mut app, &ctx);
        let besides = format!("\n{}\n{}\n", tr(lang, "Specify next point"), tr(lang, " or ["));
        assert!(text.contains(&besides), "{lang}: {besides:?} in {text:?}");
        app.session.cancel();
        app.session.cmdline("audit").unwrap();
        let text = render(&mut app, &ctx);
        let question = format!("\n{}\n [\n", tr(lang, "Fix any errors detected?"));
        assert!(text.contains(&question), "{lang}: {question:?} in {text:?}");
    }
}

#[test]
fn live_switch_translates_the_shell_without_mutating_drawing_or_automation() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.in_window_menu = true;
    app.session.state_mut().unwrap().title = "Open".into();
    let ctx = egui::Context::default();
    app.logic(&ctx);
    assert!(render(&mut app, &ctx).contains("Properties"));
    let commands = crate::control::all_commands(&app);
    let (menu_request, _) = crate::ControlRequest::new("ui.menu.list", json!({}));
    let crate::control::Outcome::Done(menu_before) = crate::control::handle(&mut app, &ctx, &menu_request) else { panic!("expected menu reply") };
    app.start("line");
    let prompt = crate::control::cmdline_state(&app);
    for language in translated() {
        app.run("ui.language", json!({ "lang": language.code })).unwrap();
        app.logic(&ctx);
        // Without a font for its script, a language stays chosen and the interface shows English.
        let shown = app.language();
        assert_eq!(shown, if crate::theme::can_show(language.code) { language.code } else { "en" });
        let text = render(&mut app, &ctx);
        // Fonts are a frame-only concern: the render above installs them.
        assert_eq!(app.fonts_language, Some(shown));
        for source in ["Properties", "File"] {
            assert!(text.contains(tr(shown, source)), "{}: {source}: {text}", language.code);
        }
        assert!(text.contains("Open"), "the drawing title must remain unchanged");
        assert_eq!(crate::control::cmdline_state(&app), prompt);
        assert_eq!(crate::control::all_commands(&app), commands);
        let crate::control::Outcome::Done(menu_after) = crate::control::handle(&mut app, &ctx, &menu_request) else { panic!("expected menu reply") };
        assert_eq!(menu_before, menu_after);
        assert_eq!(app.session.state().unwrap().title, "Open");
        assert_eq!(t("Properties"), "Properties", "language must not leak out of the render scope");
        assert!(app.run("ui.language", json!({"lang":"bad"})).is_err());
        app.run("ui.resetpalettes", json!({})).unwrap();
        assert_eq!(app.language(), shown);
    }
    // The general ui.set route saves the same preference and installs the same fonts.
    for code in ["ko", "zh", "en"] {
        let (request, _) = crate::ControlRequest::new("ui.set", json!({ "interfaceLanguage": code }));
        let _ = crate::control::handle(&mut app, &ctx, &request);
        assert_eq!(app.ui.interface_language, Preference::parse(code).unwrap());
        app.logic(&ctx);
        render(&mut app, &ctx);
        assert_eq!(app.fonts_language, Some(app.language()));
    }
    assert!(render(&mut app, &ctx).contains("Properties"));
    // The menu tree used by the control channel keeps its original labels and IDs.
    assert_eq!(crate::menus::tree(&app).first().unwrap().0, "File");
}

#[test]
fn dialogs_render_in_every_language_and_keep_their_source_ids() {
    for language in translated() {
        for (dialog, heading) in [
            ("dsettings", "Drafting Settings"),
            ("about", "Forja page"),
            ("commands", "Command Reference"),
            ("layers", "Layer Properties Manager"),
            ("qselect", "Quick Select"),
            ("parameters", "Parameters Manager"),
            ("language", "Interface Language"),
            ("hatch", "Hatch and Gradient"),
            ("options:preferences", "User Preferences"),
        ] {
            let mut app = CadApp::new(Session::new(), Services::default());
            app.ui.interface_language = Preference::parse(language.code).unwrap();
            app.ui.dialog = Some(dialog.into());
            let ctx = egui::Context::default();
            app.logic(&ctx);
            let text = render(&mut app, &ctx);
            assert!(text.contains(tr(app.language(), heading)), "{}: {dialog}: {text}", language.code);
            assert_eq!(app.ui.dialog.as_deref(), Some(dialog));
        }
    }
}

/// The letters of every catalog have glyphs in both UI families. Latin, Cyrillic and Greek come
/// from egui's bundled fonts alone, as in the web build; the scripts they lack (and Vietnamese's
/// tone-marked letters) need a font that `install_fonts` finds, and are checked only where one is
/// there.
#[test]
fn interface_fonts_cover_every_letter_in_each_catalog() {
    for language in translated() {
        let extra_font = ["ko", "zh", "zh-TW", "ja", "ar", "he", "vi", "ka"].contains(&language.code);
        if extra_font && !crate::theme::can_show(language.code) {
            continue;
        }
        let ctx = egui::Context::default();
        if extra_font {
            crate::theme::install_fonts(&ctx, language.code);
        }
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        let letters: BTreeSet<char> = language
            .source
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split('\t').nth(2))
            .flat_map(str::chars)
            .filter(|c| !c.is_ascii() && c.is_alphabetic())
            .collect();
        let missing = ctx.fonts_mut(|view| {
            let mut missing = Vec::new();
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                // In egui 0.36, has_glyph can report a false negative for glyphs in the same
                // face as the replacement character. Check the family's actual character maps.
                let chars = view.characters(&family);
                for c in &letters {
                    if !chars.contains_key(c) {
                        missing.push(format!("{family:?}: {c} (U+{:04X})", u32::from(*c)));
                    }
                }
            }
            missing
        });
        assert!(missing.is_empty(), "{}: missing glyphs: {}", language.code, missing.join(", "));
    }
}

/// Chinese shows only with a font for it: an installed CJK font, or one this build embedded from
/// nodalia-fonts (the web build has no system fonts). Without either the interface stays English
/// instead of drawing boxes, and choosing it says why.
#[test]
fn chinese_needs_a_cjk_font() {
    assert_eq!(locale_language("zh-CN"), Some("zh"));
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "zh"})).unwrap();
    assert_eq!(r["interfaceLanguage"], "zh");
    let shown = crate::theme::can_show("zh");
    assert_eq!(app.language(), if shown { "zh" } else { "en" });
    assert_eq!(r["shown"], app.language());
    assert!(crate::theme::can_show("uk") && crate::theme::can_show("en"));
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Chinese font")));
    }
}

#[test]
fn korean_without_a_hangul_font_stays_english_and_says_why() {
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "ko"})).unwrap();
    let shown = crate::theme::can_show("ko");
    assert_eq!(r["shown"], if shown { "ko" } else { "en" });
    assert_eq!(app.ui.interface_language, Preference::Korean);
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No font covers the Korean interface")));
        assert_eq!(Preference::Korean.name(), "Korean");
    }
}

#[test]
fn korean_ui_fonts_cover_the_language_picker_in_both_families() {
    if !crate::theme::can_show("ko") {
        return;
    }
    // The picker shows 한국어 in an English interface only when the CJK fonts loaded in every
    // language cover Hangul; the Korean interface itself always does, with a fallback font.
    let ctx = egui::Context::default();
    let english = crate::theme::cjk_covers_hangul();
    assert_eq!(with_language("en", || Preference::Korean.name()), if english { "한국어" } else { "Korean" });
    assert_eq!(with_language("ko", || Preference::Korean.name()), "한국어");
    crate::theme::install_fonts(&ctx, if english { "en" } else { "ko" });
    let mut output = ctx.run_ui(Default::default(), |_| {});
    output.textures_delta.clear();
    let missing = ctx.fonts_mut(|view| {
        let mut missing = Vec::new();
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            let chars = view.characters(&family);
            for c in "한국어".chars() {
                if !chars.contains_key(&c) {
                    missing.push(format!("{family:?}: {c}"));
                }
            }
        }
        missing
    });
    assert!(missing.is_empty(), "missing Korean picker glyphs: {}", missing.join(", "));
}

/// A Georgian noun stays singular after a numeral, so one count form; the Dimension menu and the
/// dimension object take different words. Mtavruli (U+1C90–U+1CBF) is a display style, not upper
/// case: never in the catalog.
#[test]
fn georgian_counts_menu_headings_and_no_mtavruli() {
    with_language("ka", || {
        for n in [0, 1, 2, 5, 21, u64::MAX] {
            assert_eq!(count(n, "{n} commit", "{n} commits"), format!("{n} კომიტი"));
        }
        assert_eq!(menu("Dimension"), "ზომების დატანა");
        assert_eq!(t("Dimension"), "ზომა");
    });
    let mtavruli: Vec<char> = include_str!("ka.tsv").chars().filter(|c| ('\u{1c90}'..='\u{1cbf}').contains(c)).collect();
    assert!(mtavruli.is_empty(), "{mtavruli:?}");
}

/// The production font chain covers alphanumeric ASCII in proportional and monospace, plus ⌘ ⇧ ↩ … − in proportional and ⇧ in monospace.
#[test]
fn production_font_chain_covers_latin_and_shortcut_symbols() {
    // Exercise the same chain the app installs: the workspace egui dependency enables
    // `default_fonts` and `monochrome_emoji_fonts` in production, so web and native builds
    // always start with bounded Latin and monochrome icon faces instead of an empty family.
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx, "en");
    let mut output = ctx.run_ui(Default::default(), |_| {});
    output.textures_delta.clear();
    ctx.fonts_mut(|view| {
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789".chars() {
                assert!(view.has_glyph(&egui::FontId::new(12.0, family.clone()), c), "Latin {c:?} missing in {family:?}");
            }
        }
        // Proportional shortcut labels (`Button::shortcut_text` and the translated menus) use
        // these symbols: ⌘ from the monochrome icon face, ⇧ from Hack as a bounded fallback.
        for c in ['\u{2318}', '\u{21e7}', '\u{21a9}', '\u{2026}', '\u{2212}'] {
            assert!(view.has_glyph(&egui::FontId::proportional(12.0), c), "U+{:04X} missing in Proportional", c as u32);
        }
        assert!(view.has_glyph(&egui::FontId::monospace(12.0), '\u{21e7}'), "U+21E7 shift symbol missing in Monospace");
    });
}

/// #1129: in Chinese every menu, submenu, command, tool palette and object-snap label is
/// translated, so no menu shows English entries.
#[test]
fn chinese_menus_and_commands_are_fully_translated() {
    assert_eq!(missing_commands_menus_tools_and_snap_labels("zh"), Vec::<String>::new());
}

/// Bosnian counts: 1, 21 `one`; 2–4, 22–24 (not 12–14) `few`; everything else `other`.
#[test]
fn bosnian_counts_take_one_few_other() {
    let forms: Vec<usize> = [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 111].into_iter().map(plural_uk).collect();
    assert_eq!(forms, [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 2]);
    assert_eq!(Preference::parse("bs"), Some(Preference::Bosnian));
    assert_eq!(Preference::Bosnian.native_name(), "Bosanski");
}

/// Vietnamese has one form for every count, and shows only with an interface font that has its
/// tone-marked letters; without one it stays English and says why.
#[test]
fn vietnamese_takes_one_form_and_needs_a_font_with_its_letters() {
    assert_eq!(Preference::parse("vi"), Some(Preference::Vietnamese));
    assert_eq!(Preference::Vietnamese.native_name(), "Tiếng Việt");
    let vi = LANGUAGES.iter().find(|l| l.code == "vi").unwrap();
    assert_eq!(vi.plural_forms, 1);
    assert!([0, 1, 2, 5, 21, 111].into_iter().all(|n| (vi.plural)(n) == 0));
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "vi"})).unwrap();
    let shown = crate::theme::can_show("vi");
    assert_eq!(r["shown"], if shown { "vi" } else { "en" });
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("Vietnamese letters")));
        assert_eq!(Preference::Vietnamese.name(), "Vietnamese");
    }
}

#[test]
fn polish_plural_forms() {
    for (n, expected) in [(0, 2), (1, 0), (2, 1), (4, 1), (5, 2), (12, 2), (14, 2), (21, 2), (22, 1), (24, 1), (25, 2), (101, 2), (102, 1), (112, 2)]
    {
        assert_eq!(plural_pl(n), expected, "n={n}");
    }
}

/// The suite's 29 languages are all registered, each with its own name in the picker, and the
/// registry, the preferences and the catalogs agree on the list.
#[test]
fn every_suite_language_is_registered() {
    let suite = [
        "ar", "bg", "bs", "cs", "da", "de", "es", "fi", "fr", "he", "hu", "id", "it", "ja", "ka", "ko", "nb", "nl", "pl", "pt-BR", "ro", "ru", "sr",
        "sv", "tr", "uk", "vi", "zh", "zh-TW",
    ];
    assert_eq!(suite.len(), 29);
    for code in suite {
        assert!(LANGUAGES.iter().any(|l| l.code == code && !l.source.is_empty()), "{code} has no catalog");
        assert!(Preference::parse(code).is_some(), "{code} has no preference");
    }
    // Greek predates the suite's list and stays; English is the source language.
    assert_eq!(LANGUAGES.len(), suite.len() + 2);
    assert_eq!(Preference::ALL.len(), LANGUAGES.len() + 1, "Auto and every language");
    for preference in Preference::ALL.into_iter().filter(|p| *p != Preference::Auto) {
        assert!(LANGUAGES.iter().any(|l| l.code == preference.code()), "{}", preference.code());
    }
    for (code, name) in [
        ("bg", "Български"),
        ("da", "Dansk"),
        ("fi", "Suomi"),
        ("he", "עברית"),
        ("id", "Bahasa Indonesia"),
        ("ja", "日本語"),
        ("nb", "Norsk bokmål"),
        ("nl", "Nederlands"),
        ("ro", "Română"),
        ("sr", "Српски"),
        ("zh-TW", "繁體中文"),
    ] {
        assert_eq!(Preference::parse(code).unwrap().native_name(), name);
    }
    let picker = Preference::for_picker();
    assert_eq!(picker.len(), Preference::ALL.len());
    let pos = |code: &str| picker.iter().position(|p| p.code() == code).unwrap();
    assert!(
        pos("id") < pos("bs") && pos("bs") < pos("cs") && pos("cs") < pos("da") && pos("da") < pos("de"),
        "Bahasa, Bosanski, Čeština, Dansk, Deutsch"
    );
    assert!(pos("fr") < pos("nl") && pos("nl") < pos("nb") && pos("nb") < pos("pl"), "Français, Nederlands, Norsk, Polski");
    assert!(pos("pl") < pos("ro") && pos("ro") < pos("fi") && pos("fi") < pos("sv"), "Polski, Română, Suomi, Svenska");
    assert!(pos("tr") < pos("bg"), "Latin names come before Cyrillic");
}

/// Hebrew, Romanian and the other new rules (CLDR integer counts).
#[test]
fn hebrew_and_romanian_counts_follow_cldr() {
    assert_eq!([0, 1, 2, 3, 10, 20, 100, u64::MAX].map(plural_he), [2, 0, 1, 2, 2, 2, 2, 2]);
    assert_eq!([0, 1, 2, 19, 20, 21, 101, 102, 119, 120, u64::MAX].map(plural_ro), [1, 0, 1, 1, 2, 2, 2, 1, 1, 2, 1]);
    for (code, forms) in [("he", 3), ("ro", 3), ("sr", 3), ("bg", 2), ("da", 2), ("fi", 2), ("nb", 2), ("nl", 2), ("id", 1), ("ja", 1), ("zh-TW", 1)]
    {
        assert_eq!(LANGUAGES.iter().find(|l| l.code == code).unwrap().plural_forms, forms, "{code}");
    }
    // Serbian takes the Ukrainian rule: one (1, 21), few (2-4, 22-24), other (11-14, 5-20).
    let sr = LANGUAGES.iter().find(|l| l.code == "sr").unwrap();
    assert_eq!([0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 111].map(sr.plural), [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 2]);
    with_language("he", || {
        assert_eq!(count(1, "{n} commit", "{n} commits"), "1 commit");
        assert_eq!(count(2, "{n} commit", "{n} commits"), "2 commits");
    });
    with_language("ro", || {
        assert_eq!(count(1, "{n} commit", "{n} commits"), "1 commit");
        assert_eq!(count(3, "{n} commit", "{n} commits"), "3 commit-uri");
        assert_eq!(count(20, "{n} commit", "{n} commits"), "20 de commit-uri");
    });
}

/// 日本語, עברית and 繁體中文 need glyphs egui doesn't bundle: without a font the interface stays
/// English and the picker names the language in English (as Korean does).
#[test]
fn japanese_hebrew_and_traditional_chinese_show_only_with_a_font() {
    for (code, english) in [("ja", "Japanese"), ("he", "Hebrew"), ("zh-TW", "Traditional Chinese")] {
        let mut app = CadApp::new(Session::new(), Services::default());
        let r = app.run("ui.language", json!({ "lang": code })).unwrap();
        assert_eq!(r["interfaceLanguage"], code);
        let shown = crate::theme::can_show(code);
        assert_eq!(r["shown"], if shown { code } else { "en" }, "{code}");
        assert_eq!(app.language(), if shown { code } else { "en" });
        if !shown {
            assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains(english)), "{code}: {:?}", app.status);
        }
    }
    // The picker's own names fall back to English exactly when the language can't be drawn.
    assert_eq!(with_language("en", || Preference::Japanese.name()), if crate::theme::can_show("ja") { "日本語" } else { "Japanese" });
    assert_eq!(with_language("en", || Preference::Hebrew.name()), if crate::theme::shows_hebrew("en") { "עברית" } else { "Hebrew" });
    assert_eq!(with_language("he", || Preference::Hebrew.name()), if crate::theme::can_show("he") { "עברית" } else { "Hebrew" });
}

/// Catalogs are stored in logical order: nothing pre-reverses a right-to-left string (egui's bidi
/// pass lays it out), so no Hebrew or Arabic row holds an explicit directional override.
#[test]
fn right_to_left_catalogs_are_in_logical_order() {
    for code in ["ar", "he"] {
        let source = LANGUAGES.iter().find(|l| l.code == code).unwrap().source;
        let overrides: Vec<char> = source.chars().filter(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect();
        assert!(overrides.is_empty(), "{code}: {overrides:?}");
    }
    // "Open" is פתיחה: it starts with פ (U+05E4), the first letter, not the last.
    with_language("he", || assert!(t("Open").starts_with('\u{05e4}'), "{}", t("Open")));
}

#[test]
fn the_recovery_and_manager_dialogs_speak_spanish() {
    with_language("es", || {
        assert_eq!(t("Close Forja"), "Cerrar Forja");
        assert_eq!(t("Sync"), "Sincronizar");
        assert_eq!(t("This drawing has no layouts."), "Este dibujo no tiene presentaciones.");
    });
    with_language("en", || assert_eq!(t("Close Forja"), "Close Forja"));
}

/// Each separate piece of text a frame paints, one line at a time.
fn painted_lines(shapes: &[egui::epaint::ClippedShape]) -> BTreeSet<String> {
    painted_text(shapes).lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// The text one surface paints in `language`: the dialog (if any), over the window's own chrome.
fn surface_lines(language: Preference, dialog: Option<&str>) -> BTreeSet<String> {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.in_window_menu = true;
    app.ui.interface_language = language;
    app.ui.dialog = dialog.map(str::to_owned);
    let ctx = egui::Context::default();
    app.logic(&ctx);
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))), ..Default::default() };
    let mut lines = BTreeSet::new();
    for _ in 0..3 {
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        lines = painted_lines(&output.shapes);
        output.textures_delta.clear();
    }
    lines
}

/// Every dialog the app can show, by the name `ui.dialog` takes.
fn dialog_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "spacemouse",
        "language",
        "layers",
        "qselect",
        crate::filterdlg::DIALOG,
        crate::pastedlg::DIALOG,
        crate::block_authoring::states::DIALOG,
        crate::block_authoring::lookup::DIALOG,
        "parameters",
        "dsettings",
        "units",
        "hatch",
        "aliasedit",
        "find",
        crate::keys::DIALOG,
        "about",
        "preview",
        "commands",
        "bedit",
        "authoring",
        "stylesmanager",
        "battman",
        "linetype",
        "ptype",
        "textstyle",
        "tablestyle",
        "mleaderstyle",
        "pagesetup",
        "csettings",
        "namedvports",
        "plot",
    ]
    .iter()
    .map(|n| (*n).to_owned())
    .collect();
    names.extend(["display", "files", "drafting", "selection", "preferences", "profiles", "assistant"].iter().map(|id| format!("options:{id}")));
    names
}

/// Lines a surface paints the same in English and in `language` although the catalog translates
/// them: text drawn without going through the catalog.
fn untranslated_lines(language: &Language, dialog: Option<&str>) -> Vec<String> {
    let preference = Preference::parse(language.code).unwrap();
    let english = surface_lines(Preference::English, dialog);
    let translated = surface_lines(preference, dialog);
    english.intersection(&translated).filter(|line| tr(language.code, line) != line.as_str()).cloned().collect()
}

/// A screen that paints a line the Spanish catalog translates, without going through the catalog,
/// shows English to everyone who runs Forja in Spanish.
#[test]
fn spanish_interface_draws_no_line_the_catalog_translates_in_english() {
    let spanish = LANGUAGES.iter().find(|l| l.code == "es").unwrap();
    let mut failures = Vec::new();
    for dialog in std::iter::once(None).chain(dialog_names().into_iter().map(Some)) {
        let lines = untranslated_lines(spanish, dialog.as_deref());
        if !lines.is_empty() {
            failures.push(format!("{}: {lines:?}", dialog.as_deref().unwrap_or("main window")));
        }
    }
    assert!(failures.is_empty(), "lines drawn in English although Spanish has them:\n{}", failures.join("\n"));
}

/// Prints, per surface, the lines that read the same in English and Spanish and that the catalog
/// does not know either: `cargo test -p forja-ui-egui --lib -- --ignored --nocapture untranslated_report`.
#[test]
#[ignore = "a report"]
fn untranslated_report() {
    let spanish = LANGUAGES.iter().find(|l| l.code == "es").unwrap();
    for dialog in std::iter::once(None).chain(dialog_names().into_iter().map(Some)) {
        let preference = Preference::Spanish;
        let english = surface_lines(Preference::English, dialog.as_deref());
        let translated = surface_lines(preference, dialog.as_deref());
        let same: Vec<_> = english.intersection(&translated).filter(|l| l.chars().any(|c| c.is_alphabetic())).collect();
        println!("== {}", dialog.as_deref().unwrap_or("main window"));
        for line in same {
            let note = if tr(spanish.code, line) != line.as_str() { " [HAS ROW]" } else { "" };
            println!("   {line}{note}");
        }
    }
}

#[test]
fn the_window_leaves_its_menu_bar_to_the_desktops_global_menu() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.in_window_menu = true;
    let ctx = egui::Context::default();
    app.logic(&ctx);
    assert!(render(&mut app, &ctx).contains("Civil"), "the in-window bar lists the Civil menu");
    app.global_menu = true;
    assert!(!render(&mut app, &ctx).contains("Civil"), "the desktop's top bar shows the menus instead");
    assert!(app.ui.in_window_menu, "the saved preference is not touched");
    app.global_menu = false;
    assert!(render(&mut app, &ctx).contains("Civil"), "the bar comes back when the registrar goes away");
}
