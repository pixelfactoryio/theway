use std::io;
use std::path::Path;

use super::CliError;
use crate::io::PathError;

#[test]
fn a_one_line_error_renders_as_one_theway_line() {
    assert_eq!(
        CliError::Message("--input x: given twice".into()).lines(),
        ["theway: --input x: given twice"]
    );
    assert_eq!(
        CliError::Refused("x already exists — not archiving.".into()).lines(),
        ["theway: x already exists — not archiving."]
    );
}

#[test]
fn lines_render_every_error_line_then_every_detail_line() {
    let e = CliError::Lines {
        errors: vec!["a: one".into(), "a: two".into()],
        details: vec!["  detail".into(), "Fix it.".into()],
    };
    assert_eq!(
        e.lines(),
        ["theway: a: one", "theway: a: two", "  detail", "Fix it."]
    );
}

#[test]
fn a_path_error_renders_as_its_own_text() {
    let path = CliError::from(PathError::new(
        Path::new("/h/x"),
        io::Error::new(io::ErrorKind::NotFound, "gone"),
    ));
    assert_eq!(path.lines(), ["theway: /h/x: gone"]);
}
