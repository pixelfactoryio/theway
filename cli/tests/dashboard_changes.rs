//! The port of the server-code test of `test/dashboard-changes.test.ts`: `tildePath`.

use std::path::{MAIN_SEPARATOR_STR as SEP, PathBuf};
use theway::dashboard::changes::tilde_path;

fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

#[test]
fn the_folder_is_written_with_tilde_when_under_the_user_s_home_directory() {
    let me = join(&[SEP, "home", "me"]);
    let change = [".theway", "projects", "-p", "changes", "add-a"];
    let under: Vec<&str> = [me.as_str()].into_iter().chain(change).collect();
    let tilde: Vec<&str> = ["~"].into_iter().chain(change).collect();
    assert_eq!(tilde_path(&join(&under), &me), join(&tilde));
    assert_eq!(tilde_path(&me, &me), "~");
    let media = join(&[SEP, "home", "media", "x"]);
    assert_eq!(tilde_path(&media, &me), media);
    let srv = join(&[SEP, "srv", "theway", "x"]);
    assert_eq!(tilde_path(&srv, &format!("{me}{SEP}")), srv);
    assert_eq!(
        tilde_path(&join(&[me.as_str(), "x"]), &format!("{me}{SEP}")),
        join(&["~", "x"])
    );
}
