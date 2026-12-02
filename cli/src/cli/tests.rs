use std::path::Path;

use super::plugin_warning;

const PLUGIN: &str = "/c/skills/theway";

fn warning(manifest: Option<&str>) -> Option<String> {
    plugin_warning(Path::new(PLUGIN), manifest.map(str::as_bytes), "1.2.3")
}

#[test]
fn a_plugin_of_another_version_gives_the_warning() {
    assert_eq!(
        warning(Some(r#"{"name": "theway", "version": "1.0.0"}"#)),
        Some(format!(
            "the plugin in {PLUGIN} is 1.0.0 and theway is 1.2.3; run theway install, then /reload-plugins"
        ))
    );
}

#[test]
fn a_plugin_of_the_same_version_gives_none() {
    assert_eq!(warning(Some(r#"{"version": "1.2.3"}"#)), None);
}

#[test]
fn a_missing_or_invalid_plugin_json_gives_none() {
    assert_eq!(warning(None), None);
    assert_eq!(warning(Some("{")), None);
    assert_eq!(warning(Some("")), None);
    assert_eq!(warning(Some(r#"["1.0.0"]"#)), None);
}

#[test]
fn a_missing_or_non_string_version_gives_none() {
    assert_eq!(warning(Some(r#"{"name": "theway"}"#)), None);
    assert_eq!(warning(Some(r#"{"version": 1}"#)), None);
    assert_eq!(warning(Some(r#"{"version": null}"#)), None);
}
