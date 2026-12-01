//! The ports of the in-process tests of `test/install.test.ts`.

use theway::config::opt_in_keys;
use theway::install::{OPT_IN_HINTS, rule_path};

#[test]
fn rule_path_is_abs_on_posix_and_drive_form_on_windows() {
    assert_eq!(rule_path("/data/tw", false), "//data/tw");
    assert_eq!(rule_path(r"C:\Users\a\theway", true), "//c/Users/a/theway");
    assert_eq!(rule_path(r"D:\tw", true), "//d/tw");
}

#[cfg(windows)]
#[test]
fn expand_home_expands_tilde_backslash_under_the_users_home() {
    use theway::install::expand_home;
    use theway::io::home_dir;
    assert_eq!(expand_home(r"~\x"), Ok(home_dir().join("x")));
}

#[test]
fn the_standards_prompt_hints_are_the_comments_above_each_opt_in_key_of_the_shipped_config() {
    let keys: Vec<String> = OPT_IN_HINTS.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(keys, opt_in_keys());
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../plugin/home/config.yaml"
    ))
    .expect("read the shipped config.yaml");
    let lines: Vec<&str> = text.split('\n').collect();
    for (key, hint) in OPT_IN_HINTS {
        let i = lines
            .iter()
            .position(|l| *l == format!("  {key}:"))
            .expect("the key is in the shipped config");
        assert!(i > 0);
        assert_eq!(lines[i - 1], format!("  # {hint}"));
        assert_eq!(lines[i + 1], "    enabled: false");
    }
}
