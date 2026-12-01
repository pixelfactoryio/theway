use std::io;
use std::path::{Path, PathBuf};

use super::CliError;
use crate::io::PathError;
use crate::store::{StoreCode, StoreError};

#[test]
fn a_one_line_error_renders_as_one_theway_line() {
    assert_eq!(
        CliError::Message("no workflow sets default: true".into()).lines(),
        ["theway: no workflow sets default: true"]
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
fn an_io_error_names_the_path_and_the_cause() {
    let e = CliError::Io {
        path: PathBuf::from("config.yaml"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
    };
    assert_eq!(e.lines(), ["theway: config.yaml: cannot be read: denied"]);
}

#[test]
fn path_and_store_errors_render_as_their_own_text() {
    let path = CliError::from(PathError::new(
        Path::new("/h/x"),
        io::Error::new(io::ErrorKind::NotFound, "gone"),
    ));
    assert_eq!(path.lines(), ["theway: /h/x: gone"]);
    let store = CliError::from(StoreError::Refused(
        StoreCode::Missing,
        "x not found".into(),
    ));
    assert_eq!(store.lines(), ["theway: x not found"]);
}
