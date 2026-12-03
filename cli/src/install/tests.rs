use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use tempfile::TempDir;

use super::*;
use super::{apply::*, disk::*, env::*, files::*, on_path::*, plan::*, settings::*};
use crate::config::opt_in_keys;
use crate::error::CliError;
use crate::io::{HomeSource, shown, temp_path};

#[test]
fn rule_path_is_abs_on_posix_and_drive_form_on_windows() {
    assert_eq!(rule_path("/data/tw", false), "//data/tw");
    assert_eq!(rule_path(r"C:\Users\a\theway", true), "//c/Users/a/theway");
    assert_eq!(rule_path(r"D:\tw", true), "//d/tw");
}

#[cfg(windows)]
#[test]
fn expand_home_expands_tilde_backslash_under_the_users_home() {
    let user = std::env::home_dir().expect("home");
    assert_eq!(expand_home(r"~\x", &user, None), Ok(user.join("x")));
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

/// A test machine under a temp folder: a user home, a Claude home, an install dir, a custom data home named by
/// `THEWAY_HOME`, and a built binary that is not the installed one.
struct Machine {
    _temp: TempDir,
    root: PathBuf,
    ienv: InstallEnv,
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

fn marked(extra: &str) -> String {
    format!(
        "{}{extra}",
        std::str::from_utf8(&BINARY_MARKER).expect("UTF-8")
    )
}

fn machine() -> Machine {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = dunce::canonicalize(temp.path()).expect("canonical");
    let dir = root.join("home");
    fs::create_dir_all(&dir).expect("mkdir");
    let user = UserHome {
        default_home: dir.join(".theway"),
        dir: dir.clone(),
    };
    let exe = root.join("build").join("theway-built");
    put(&exe, &marked(" built"));
    let ienv = InstallEnv {
        home: root.join("data"),
        source: HomeSource::Env,
        recorded: user.default_home.clone(),
        claude: root.join("claude"),
        channel: Channel::Standalone,
        install_dir: root.join("bin"),
        pointer: dir.join(".config").join("theway").join("home"),
        path_dirs: vec![],
        running: Some(identity(&exe, None)),
        exe: Some(exe),
        interactive: false,
        user,
        cwd: None,
    };
    Machine {
        _temp: temp,
        root,
        ienv,
    }
}

fn refusal(result: Result<Plan, InstallError>) -> String {
    match result {
        Err(InstallError::Refused(message)) => message,
        Err(other) => panic!("not a refusal: {other:?}"),
        Ok(_) => panic!("planned"),
    }
}

fn stopped(result: Result<Applied, InstallError>) -> (String, Vec<String>, Option<String>) {
    match result {
        Err(InstallError::Stopped {
            cause,
            written,
            init_error,
            ..
        }) => (cause, written, init_error),
        Err(other) => panic!("not a stop: {other:?}"),
        Ok(_) => panic!("applied"),
    }
}

fn request<'a>(home: Option<&'a str>, standards: Option<&'a str>) -> Request<'a> {
    Request {
        home,
        standards,
        asked_home: None,
    }
}

fn quiet(_: &str) {}

#[test]
fn plan_refuses_an_invalid_home_flag() {
    let m = machine();
    assert_eq!(
        refusal(plan(&m.ienv, &request(Some("rel/data"), None))),
        "invalid --home 'rel/data': must be an absolute path or start with ~/; nothing was changed"
    );
}

#[test]
fn plan_refuses_a_home_flag_that_differs_from_theway_home() {
    let m = machine();
    let other = m.root.join("other");
    let flag = shown(&other);
    assert_eq!(
        refusal(plan(&m.ienv, &request(Some(&flag), None))),
        format!(
            "--home {flag} and THEWAY_HOME {} differ; unset THEWAY_HOME or drop --home; nothing was changed",
            shown(&m.root.join("data"))
        )
    );
}

#[test]
fn plan_refuses_the_users_home_a_parent_of_it_and_a_glob_character() {
    let mut m = machine();
    m.ienv.source = HomeSource::Default;
    let refused = |home: &Path, reason: &str| {
        format!(
            "refusing data home {}: {reason}; set THEWAY_HOME or --home to a dedicated folder",
            shown(home)
        )
    };
    for home in [m.ienv.user.dir.clone(), m.root.clone()] {
        let flag = shown(&home);
        assert_eq!(
            refusal(plan(&m.ienv, &request(Some(&flag), None))),
            refused(&home, "it is your home folder or one of its parents")
        );
    }
    let glob = m.root.join("data*");
    let flag = shown(&glob);
    assert_eq!(
        refusal(plan(&m.ienv, &request(Some(&flag), None))),
        refused(&glob, "it contains a glob character or a line break")
    );
}

/// The drive check runs on the text before any canonicalize, so the share is never contacted.
#[cfg(windows)]
#[test]
fn plan_refuses_a_home_that_is_not_on_a_drive_letter() {
    let mut m = machine();
    m.ienv.source = HomeSource::Default;
    let flag = r"\\server\share\theway";
    let home = expand_home(flag, &m.ienv.user.dir, None).expect("absolute");
    assert_eq!(
        refusal(plan(&m.ienv, &request(Some(flag), None))),
        format!(
            "refusing data home {}: it is not on a drive letter; set THEWAY_HOME or --home to a dedicated folder",
            shown(&home)
        )
    );
}

#[test]
fn plan_refuses_an_unknown_or_combined_standards_flag() {
    let m = machine();
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, Some("bogus")))),
        format!(
            "unknown standard 'bogus' in --standards; valid: {}, or none",
            opt_in_keys().join(", ")
        )
    );
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, Some("none,sre")))),
        "--standards none cannot be combined with other standards"
    );
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, Some("none,none")))),
        format!(
            "unknown standard 'none' in --standards; valid: {}, or none",
            opt_in_keys().join(", ")
        )
    );
}

#[test]
fn plan_refuses_standards_on_an_existing_home() {
    let m = machine();
    let config = m.root.join("data").join("config.yaml");
    put(&config, "version: theway.config/v1\n");
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, Some("sre")))),
        format!(
            "--standards applies only to a first install; {} exists, so set standards.<key>.enabled there instead; nothing was changed",
            shown(&config)
        )
    );
}

#[test]
fn plan_refuses_invalid_settings() {
    let m = machine();
    let settings = m.ienv.claude.join("settings.json");
    for text in [
        "{",
        "[]",
        r#"{"permissions":[]}"#,
        r#"{"permissions":{"allow":{}}}"#,
    ] {
        put(&settings, text);
        assert_eq!(
            refusal(plan(&m.ienv, &request(None, None))),
            format!(
                "{} is not valid settings JSON; nothing was changed",
                shown(&settings)
            )
        );
    }
}

#[cfg(unix)]
#[test]
fn plan_refuses_a_settings_symlink_loop() {
    let m = machine();
    let settings = m.ienv.claude.join("settings.json");
    fs::create_dir_all(&m.ienv.claude).expect("mkdir");
    std::os::unix::fs::symlink(&settings, &settings).expect("symlink");
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, None))),
        format!(
            "cannot write {}: it is a symlink loop; nothing was changed",
            shown(&settings)
        )
    );
}

/// Runs `check` with `path` at `mode`, unless this process can still read it (root): then the refusal cannot happen.
#[cfg(unix)]
fn with_mode(path: &Path, mode: u32, check: impl FnOnce()) {
    use std::os::unix::fs::PermissionsExt;
    let before = fs::metadata(path).expect("meta").permissions();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    let root = rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_ok();
    if !root {
        check();
    }
    fs::set_permissions(path, before).expect("chmod back");
}

#[cfg(unix)]
#[test]
fn plan_refuses_an_unreadable_settings_file() {
    let m = machine();
    let settings = m.ienv.claude.join("settings.json");
    put(&settings, "{}\n");
    with_mode(&settings, 0o000, || {
        let message = refusal(plan(&m.ienv, &request(None, None)));
        assert!(message.starts_with(&format!("cannot read {}: ", shown(&settings))));
        assert!(message.ends_with("; nothing was changed"));
    });
}

#[cfg(unix)]
#[test]
fn plan_refuses_a_settings_folder_it_cannot_write() {
    let m = machine();
    let settings = m.ienv.claude.join("settings.json");
    fs::create_dir_all(&m.ienv.claude).expect("mkdir");
    with_mode(&m.ienv.claude, 0o555, || {
        assert_eq!(
            refusal(plan(&m.ienv, &request(None, None))),
            format!(
                "cannot write {}: {} is not writable; nothing was changed",
                shown(&settings),
                shown(&m.ienv.claude)
            )
        );
    });
}

#[test]
fn plan_refuses_a_theway_in_the_install_dir_it_did_not_write() {
    let m = machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    put(&dest, "another tool\n");
    assert_eq!(
        refusal(plan(&m.ienv, &request(None, None))),
        format!(
            "{} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder",
            shown(&dest)
        )
    );
}

#[cfg(unix)]
#[test]
fn plan_refuses_a_folder_it_cannot_write() {
    let m = machine();
    let plugin = m.ienv.claude.join("skills").join("theway");
    fs::create_dir_all(&plugin).expect("mkdir");
    with_mode(&plugin, 0o555, || {
        let message = refusal(plan(&m.ienv, &request(None, None)));
        assert!(message.starts_with(&format!("cannot write {}: ", shown(&plugin))));
        assert!(message.ends_with("; nothing was changed"));
    });
}

#[test]
fn plan_skips_the_binary_when_the_running_one_is_already_in_place() {
    let mut m = machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    put(&dest, &marked(" installed"));
    assert!(
        plan(&m.ienv, &request(None, None))
            .expect("plan")
            .write_binary
    );
    m.ienv.running = None;
    assert!(
        plan(&m.ienv, &request(None, None))
            .expect("plan")
            .write_binary
    );
    m.ienv.running = Some(identity(&dest, None));
    assert!(
        !plan(&m.ienv, &request(None, None))
            .expect("plan")
            .write_binary
    );
}

#[test]
fn the_node_era_files_are_the_extensionless_copy_and_the_shim_on_windows_only() {
    let dir = Path::new("bin");
    let names = |windows| -> Vec<(PathBuf, &str)> {
        installed_files(dir, windows)
            .into_iter()
            .map(|f| (f.path, f.label))
            .collect()
    };
    assert_eq!(names(false), [(dir.join(BINARY_NAME), "the theway binary")]);
    assert_eq!(
        names(true),
        [
            (dir.join(BINARY_NAME), "the theway binary"),
            (dir.join("theway"), "the theway binary"),
            (dir.join("theway.cmd"), "the theway shim"),
        ]
    );
}

#[cfg(windows)]
#[test]
fn plan_removes_the_node_era_copies_that_carry_the_marker() {
    let m = machine();
    let copy = m.ienv.install_dir.join("theway");
    let shim = m.ienv.install_dir.join("theway.cmd");
    put(&copy, &marked(" node"));
    put(&shim, "@echo another tool\r\n");
    assert_eq!(
        plan(&m.ienv, &request(None, None)).expect("plan").node_era,
        std::slice::from_ref(&copy)
    );
    put(&shim, &marked(" shim"));
    assert_eq!(
        plan(&m.ienv, &request(None, None)).expect("plan").node_era,
        [copy, shim]
    );
}

#[test]
fn plan_adds_the_rules_of_the_home_and_drops_the_read_rule_of_the_recorded_one() {
    let m = machine();
    let home = m.root.join("data");
    let read = |h: &Path| format!("Read({}/**)", rule_path(&shown(h), WINDOWS));
    let settings = m.ienv.claude.join("settings.json");
    put(
        &settings,
        &json!({"model": "x", "permissions": {"allow": ["Bash(git:*)", "Read(~/.theway/**)"]}})
            .to_string(),
    );
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    assert_eq!(
        planned.settings,
        Some(
            json!({"model": "x", "permissions": {"allow": ["Bash(git:*)", "Bash(theway:*)", read(&home)]}})
                .as_object()
                .expect("object")
                .clone()
        )
    );
    put(
        &settings,
        &json!({"permissions": {"allow": ["Bash(theway:*)", read(&home)]}}).to_string(),
    );
    assert_eq!(
        plan(&m.ienv, &request(None, None)).expect("plan").settings,
        None
    );
}

#[test]
fn plan_asks_standards_only_on_a_first_install_from_a_terminal_without_the_flag() {
    let mut m = machine();
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    assert!(!planned.ask_standards && planned.opt_in_note);
    m.ienv.interactive = true;
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    assert!(planned.ask_standards && !planned.opt_in_note);
    let planned = plan(&m.ienv, &request(None, Some("sre"))).expect("plan");
    assert!(!planned.ask_standards && !planned.opt_in_note);
    assert_eq!(planned.enabled, ["sre"]);
}

#[test]
fn install_asks_the_home_only_on_a_first_default_install_from_a_terminal() {
    let mut m = machine();
    m.ienv.source = HomeSource::Default;
    assert!(!asks_home(&m.ienv, &request(None, None)));
    m.ienv.interactive = true;
    assert!(asks_home(&m.ienv, &request(None, None)));
    assert!(asks_home(&m.ienv, &request(None, Some("sre"))));
    assert!(!asks_home(&m.ienv, &request(None, Some("bogus"))));
    assert!(!asks_home(&m.ienv, &request(Some("~/data"), None)));
    put(&m.ienv.user.default_home.join("config.yaml"), "x\n");
    assert!(!asks_home(&m.ienv, &request(None, None)));
    m.ienv.source = HomeSource::Env;
    assert!(!asks_home(&m.ienv, &request(None, None)));
}

#[test]
fn apply_writes_the_binary_first_then_the_node_era_removals_plugin_data_home_and_pointer() {
    let m = machine();
    let mut planned = plan(&m.ienv, &request(None, None)).expect("plan");
    let node_era = m.ienv.install_dir.join("theway-node-era");
    put(&node_era, &marked(" node"));
    planned.node_era = vec![node_era.clone()];
    // A folder where the settings go: the settings write, the last, fails.
    fs::create_dir_all(&planned.settings_target).expect("mkdir");
    let (cause, written, init_error) = stopped(apply(&planned, &mut quiet));
    assert!(cause.starts_with(&shown(&planned.settings_target)));
    assert_eq!(init_error, None);
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    assert_eq!(
        written,
        [
            format!("the theway binary at {}", shown(&dest)),
            format!("removed the Node-era copy {}", shown(&node_era)),
            format!(
                "the plugin in {}",
                shown(&m.ienv.claude.join("skills").join("theway"))
            ),
            format!("the data home {}", shown(&m.root.join("data"))),
            format!("the home pointer {}", shown(&m.ienv.pointer)),
        ]
    );
    assert!(!node_era.exists());
    assert_eq!(
        fs::read(&dest).expect("binary"),
        fs::read(m.ienv.exe.as_ref().expect("exe")).expect("built")
    );
}

#[test]
fn apply_writes_the_settings_after_the_pointer() {
    let m = machine();
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    // A folder where the pointer goes: the pointer write fails, and the settings are not written.
    fs::create_dir_all(&m.ienv.pointer).expect("mkdir");
    let (cause, written, _) = stopped(apply(&planned, &mut quiet));
    assert!(cause.starts_with(&shown(&m.ienv.pointer)));
    assert_eq!(written.len(), 3);
    assert!(written[2].starts_with("the data home "));
    assert!(!planned.settings_target.exists());
}

#[test]
fn apply_installs_everything_and_prints_inits_lines_and_the_opt_in_note() {
    let m = machine();
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    let mut out = String::new();
    let applied = apply(&planned, &mut |text| out.push_str(text)).expect("apply");
    assert_eq!(applied.plugin, m.ienv.claude.join("skills").join("theway"));
    assert!(applied.plugin.join(".claude-plugin").is_dir());
    let home = m.root.join("data");
    assert!(home.join("config.yaml").is_file());
    assert_eq!(
        fs::read_to_string(&m.ienv.pointer).expect("pointer"),
        format!("{}\n", shown(&home))
    );
    assert!(
        fs::read_to_string(&planned.settings_target)
            .expect("settings")
            .contains("Bash(theway:*)")
    );
    assert!(out.ends_with(&format!(
        "Initialized {}\nOpt-in standards are off ({}): set standards.<key>.enabled: true in {} to enable one\n",
        shown(&home),
        opt_in_keys().join(", "),
        shown(&home.join("config.yaml"))
    )));
}

#[test]
fn apply_leaves_the_running_binary_in_place() {
    let mut m = machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    put(&dest, &marked(" installed"));
    m.ienv.running = Some(identity(&dest, None));
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    apply(&planned, &mut quiet).expect("apply");
    assert_eq!(
        fs::read_to_string(&dest).expect("binary"),
        marked(" installed")
    );
}

#[test]
fn apply_stops_with_inits_error_when_the_data_home_cannot_be_written() {
    let m = machine();
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    // A file where a shipped folder goes.
    put(&m.root.join("data").join("prompts"), "not a folder\n");
    let result = apply(&planned, &mut quiet);
    let (cause, written, init_error) = stopped(result);
    assert_eq!(cause, DATA_HOME_STOP);
    assert!(init_error.is_some());
    assert_eq!(written.len(), 2);
    assert!(written[0].starts_with("the theway binary at "));
    assert!(written[1].starts_with("the plugin in "));
}

#[test]
fn install_errors_render_as_todays_lines() {
    let lines = |e: InstallError| CliError::from(e).lines();
    assert_eq!(
        lines(InstallError::Refused("no; nothing was changed".into())),
        ["theway: no; nothing was changed"]
    );
    assert_eq!(
        lines(InstallError::Cancelled),
        ["theway: install cancelled; nothing was changed"]
    );
    assert_eq!(
        lines(InstallError::Stopped {
            cause: "/b: denied".into(),
            written: vec![],
            previous_plugin: None,
            init_error: None,
        }),
        ["theway: install stopped: /b: denied; nothing was written"]
    );
    assert_eq!(
        lines(InstallError::Stopped {
            cause: "/s: denied".into(),
            written: vec!["the theway binary at /b".into(), "the plugin in /p".into()],
            previous_plugin: Some(PathBuf::from("/c/.theway-old-1")),
            init_error: None,
        }),
        [
            "theway: install stopped: /s: denied; already written: the theway binary at /b, the plugin in /p; the previous plugin is in /c/.theway-old-1"
        ]
    );
    assert_eq!(
        lines(InstallError::Stopped {
            cause: DATA_HOME_STOP.into(),
            written: vec!["the theway binary at /b".into()],
            previous_plugin: None,
            init_error: Some("/h/prompts: Not a directory".into()),
        }),
        [
            "theway: /h/prompts: Not a directory",
            "theway: install stopped: the data home could not be written; already written: the theway binary at /b",
        ]
    );
    assert_eq!(
        lines(InstallError::UninstallStopped {
            cause: "/p: denied".into(),
            removed: vec![],
        }),
        ["theway: uninstall stopped: /p: denied; nothing was removed"]
    );
    assert_eq!(
        lines(InstallError::UninstallStopped {
            cause: "/p: denied".into(),
            removed: vec!["the plugin in /c".into()],
        }),
        ["theway: uninstall stopped: /p: denied; already removed: the plugin in /c"]
    );
}

#[test]
fn replace_aside_puts_the_new_binary_in_place_and_deletes_the_old_one() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dest = temp.path().join(BINARY_NAME);
    let aside = aside_path(&dest);
    replace_aside(&dest, b"one", &aside).expect("first");
    assert_eq!(fs::read(&dest).expect("dest"), b"one");
    replace_aside(&dest, b"two", &aside).expect("second");
    assert_eq!(fs::read(&dest).expect("dest"), b"two");
    assert!(!aside.exists());
    assert!(!temp_path(&dest).exists());
}

#[test]
fn replace_aside_leaves_the_old_binary_when_it_cannot_move_it() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dest = temp.path().join(BINARY_NAME);
    fs::write(&dest, b"old").expect("write");
    let aside = temp.path().join("missing").join("aside");
    let e = replace_aside(&dest, b"new", &aside).expect_err("no folder for aside");
    assert_eq!(e.path, dest);
    assert_eq!(fs::read(&dest).expect("dest"), b"old");
    assert!(!temp_path(&dest).exists());
}

#[test]
fn the_aside_path_is_the_binary_with_old_and_the_pid() {
    assert_eq!(
        aside_path(Path::new("bin").join(BINARY_NAME).as_path()),
        Path::new("bin").join(format!("{BINARY_NAME}.old-{}", std::process::id()))
    );
}

#[test]
fn sweep_old_deletes_only_the_moved_aside_binaries() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dir = temp.path();
    for name in [
        format!("{BINARY_NAME}.old-1"),
        format!("{BINARY_NAME}.old-22"),
        "keep.txt".to_string(),
    ] {
        fs::write(dir.join(name), b"x").expect("write");
    }
    fs::create_dir(dir.join(format!("{BINARY_NAME}.old-dir"))).expect("mkdir");
    sweep_old(dir);
    let mut left: Vec<String> = fs::read_dir(dir)
        .expect("read")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let mut kept = vec![format!("{BINARY_NAME}.old-dir"), "keep.txt".to_string()];
    kept.sort();
    assert_eq!(left, kept);
}

#[test]
fn path_dirs_splits_path_and_drops_the_empty_entries() {
    let sep = if WINDOWS { ";" } else { ":" };
    let path = format!("{sep}a{sep}{sep}b{sep}");
    assert_eq!(
        path_dirs(Some(path.into())),
        [PathBuf::from("a"), PathBuf::from("b")]
    );
    assert!(path_dirs(None).is_empty());
}

#[cfg(windows)]
#[test]
fn path_dirs_keeps_a_quoted_entry_with_a_semicolon_whole() {
    assert_eq!(
        path_dirs(Some(r#""C:\a;b";C:\c"#.into())),
        [PathBuf::from(r"C:\a;b"), PathBuf::from(r"C:\c")]
    );
}

#[test]
fn check_path_computes_each_paths_identity_once() {
    let mut m = machine();
    let a = m.root.join("a");
    let b = m.root.join("b");
    let c = m.root.join("c");
    for dir in [&a, &b] {
        put(&dir.join(BINARY_NAME), "#!/bin/sh\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.join(BINARY_NAME), fs::Permissions::from_mode(0o755))
                .expect("chmod");
        }
    }
    fs::create_dir_all(&c).expect("mkdir");
    // The install folder b comes last, so the on-PATH scan reaches c and the repeated a before it stops.
    m.ienv.path_dirs = vec![a.clone(), c.clone(), a.clone(), b.clone()];
    let installed = b.join(BINARY_NAME);
    IDENTITY_CALLS.with(|calls| calls.set(0));
    let (hint, warned) = check_path(&m.ienv, &b, &installed);
    let calls = IDENTITY_CALLS.with(|calls| calls.get());
    // a's and b's copies; on Windows also the folders a, b and c, compared by identity there.
    assert_eq!(calls, if WINDOWS { 5 } else { 2 });
    assert_eq!(hint, None);
    let first = a.join(BINARY_NAME);
    assert_eq!(
        warned,
        Some(format!(
            "{} comes before {} on PATH, so the commands run it; theway copies on PATH: {}, {}",
            shown(&first),
            shown(&installed),
            shown(&first),
            shown(&installed)
        ))
    );
}

#[test]
fn copies_on_path_leaves_out_npms_node_modules_bin_folders() {
    let m = machine();
    let npx = m
        .root
        .join("_npx")
        .join("abc")
        .join("node_modules")
        .join(".bin");
    let other = m.root.join("other");
    for dir in [&npx, &other] {
        put(&dir.join(BINARY_NAME), "#!/bin/sh\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.join(BINARY_NAME), fs::Permissions::from_mode(0o755))
                .expect("chmod");
        }
    }
    let mut ids = Identities::new(None);
    let copies: Vec<PathBuf> = copies_on_path(&[npx, other.clone()], &mut ids)
        .into_iter()
        .map(|(copy, _)| copy)
        .collect();
    assert_eq!(copies, [other.join(BINARY_NAME)]);
}

fn installed_machine() -> Machine {
    let m = machine();
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    apply(&planned, &mut quiet).expect("apply");
    m
}

#[test]
fn uninstall_plan_refuses_invalid_settings() {
    let m = installed_machine();
    let settings = m.ienv.claude.join("settings.json");
    fs::write(&settings, "{").expect("write");
    match uninstall_plan(&m.ienv) {
        Err(InstallError::Refused(message)) => assert_eq!(
            message,
            format!(
                "{} is not valid settings JSON; nothing was changed",
                shown(&settings)
            )
        ),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn uninstall_plan_removes_theways_files_and_drops_its_rules() {
    let mut m = installed_machine();
    // The env names the custom home through the pointer now.
    m.ienv.recorded = m.root.join("data");
    let planned = uninstall_plan(&m.ienv).expect("plan");
    assert!(planned.had_plugin && planned.had_pointer);
    assert_eq!(
        planned
            .files
            .iter()
            .map(|f| f.path.clone())
            .collect::<Vec<_>>(),
        [m.ienv.install_dir.join(BINARY_NAME)]
    );
    assert_eq!(planned.moved_aside, None);
    assert_eq!(
        planned.settings,
        Some(
            json!({"permissions": {"allow": []}})
                .as_object()
                .expect("object")
                .clone()
        )
    );
}

#[test]
fn uninstall_apply_names_what_it_removed_when_a_later_step_fails() {
    let m = installed_machine();
    let planned = uninstall_plan(&m.ienv).expect("plan");
    fs::remove_file(&m.ienv.pointer).expect("rm");
    fs::create_dir(&m.ienv.pointer).expect("mkdir");
    match uninstall_apply(&planned) {
        Err(InstallError::UninstallStopped { removed, .. }) => assert_eq!(
            removed,
            [
                format!("the plugin in {}", shown(&planned.plugin)),
                format!(
                    "the theway binary at {}",
                    shown(&m.ienv.install_dir.join(BINARY_NAME))
                ),
            ]
        ),
        other => panic!("not stopped: {other:?}"),
    }
}

#[test]
fn the_channel_is_the_variable_then_a_homebrew_keg_with_its_receipt_else_standalone() {
    let keg = Path::new("/opt/homebrew/Cellar/theway/1.2.3/bin/theway");
    let local = Path::new("/home/u/.local/bin/theway");
    let var = |v: &str| Some(std::ffi::OsString::from(v));
    assert_eq!(
        channel(var("npx").as_deref(), Some(local), false),
        Channel::Npx
    );
    assert_eq!(
        channel(var("npm").as_deref(), Some(local), false),
        Channel::Npm
    );
    // The variable comes first.
    assert_eq!(
        channel(var("npm").as_deref(), Some(keg), true),
        Channel::Npm
    );
    assert_eq!(
        channel(var("npx").as_deref(), Some(keg), true),
        Channel::Npx
    );
    // Any other value goes on to the next rule.
    for other in ["", "NPM", " npm", "brew", "homebrew"] {
        assert_eq!(
            channel(var(other).as_deref(), Some(keg), true),
            Channel::Homebrew
        );
        assert_eq!(
            channel(var(other).as_deref(), Some(local), true),
            Channel::Standalone
        );
    }
    assert_eq!(channel(None, Some(keg), true), Channel::Homebrew);
    assert_eq!(channel(None, Some(keg), false), Channel::Standalone);
    assert_eq!(channel(None, None, true), Channel::Standalone);
    for path in [
        "/opt/homebrew/Cellar/other/1.2.3/bin/theway",
        "/opt/homebrew/Cellar/theway/1.2.3/bin/other",
        "/opt/homebrew/Cellar/theway/1.2.3/libexec/theway",
        "/opt/homebrew/cellar/theway/1.2.3/bin/theway",
        "/opt/homebrew/Cellar/Theway/1.2.3/bin/theway",
        "/opt/homebrew/Cellar/theway/bin/theway",
        "/opt/homebrew/bin/theway",
        "Cellar/theway/1.2.3/bin/theway.exe",
    ] {
        assert_eq!(
            channel(None, Some(Path::new(path)), true),
            Channel::Standalone,
            "{path}"
        );
    }
}

#[test]
fn the_homebrew_keg_is_the_version_folder_of_the_running_binary() {
    assert_eq!(
        homebrew_keg(Path::new("/opt/homebrew/Cellar/theway/1.2.3/bin/theway")),
        Some(PathBuf::from("/opt/homebrew/Cellar/theway/1.2.3"))
    );
    assert_eq!(
        homebrew_keg(Path::new("Cellar/theway/1.2.3/bin/theway")),
        Some(PathBuf::from("Cellar/theway/1.2.3"))
    );
    assert_eq!(homebrew_keg(Path::new("theway/1.2.3/bin/theway")), None);
    assert_eq!(
        homebrew_keg(Path::new("/x/Cellar/theway/1.2.3/bin/theway/..")),
        None
    );
}

#[test]
fn plan_copies_the_binary_and_names_it_for_standalone_and_npx() {
    let mut m = machine();
    for ch in [Channel::Standalone, Channel::Npx] {
        m.ienv.channel = ch;
        let planned = plan(&m.ienv, &request(None, None)).expect("plan");
        assert!(planned.write_binary);
        assert_eq!(planned.another_copy, None);
        let plugin = m.ienv.claude.join("skills").join("theway");
        assert_eq!(
            install_line(&planned, &plugin),
            format!(
                "Installed theway {} to {} (theway@skills-dir), {} and {}. Start a new Claude Code session or run /reload-plugins.\n",
                env!("THEWAY_VERSION"),
                shown(&plugin),
                shown(&m.ienv.install_dir.join(BINARY_NAME)),
                shown(&m.root.join("data"))
            )
        );
    }
}

#[test]
fn plan_writes_no_binary_under_homebrew_and_npm_and_the_line_leaves_it_out() {
    let mut m = machine();
    for ch in [Channel::Homebrew, Channel::Npm] {
        m.ienv.channel = ch;
        let planned = plan(&m.ienv, &request(None, None)).expect("plan");
        assert!(!planned.write_binary);
        assert_eq!(planned.another_copy, None);
        let plugin = m.ienv.claude.join("skills").join("theway");
        assert_eq!(
            install_line(&planned, &plugin),
            format!(
                "Installed theway {} to {} (theway@skills-dir) and {}. Start a new Claude Code session or run /reload-plugins.\n",
                env!("THEWAY_VERSION"),
                shown(&plugin),
                shown(&m.root.join("data"))
            )
        );
    }
}

#[test]
fn apply_under_npm_writes_no_binary() {
    let mut m = machine();
    m.ienv.channel = Channel::Npm;
    let planned = plan(&m.ienv, &request(None, None)).expect("plan");
    apply(&planned, &mut quiet).expect("apply");
    assert!(!occupied(&m.ienv.install_dir.join(BINARY_NAME)));
    assert!(!m.ienv.install_dir.exists());
}

#[test]
fn plan_leaves_an_unrelated_theway_alone_under_homebrew_and_npm() {
    let mut m = machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    put(&dest, "another tool\n");
    for ch in [Channel::Homebrew, Channel::Npm] {
        m.ienv.channel = ch;
        let planned = plan(&m.ienv, &request(None, None)).expect("plan");
        assert!(!planned.write_binary);
        assert_eq!(planned.another_copy, None);
        assert_eq!(another_copy_warning(&planned), None);
    }
}

#[cfg(unix)]
#[test]
fn an_install_dir_it_cannot_write_blocks_only_standalone_and_npx() {
    let mut m = machine();
    fs::create_dir_all(&m.ienv.install_dir).expect("mkdir");
    let dir = m.ienv.install_dir.clone();
    with_mode(&dir, 0o555, || {
        for ch in [Channel::Standalone, Channel::Npx] {
            m.ienv.channel = ch;
            assert!(
                refusal(plan(&m.ienv, &request(None, None)))
                    .starts_with(&format!("cannot write {}: ", shown(&dir)))
            );
        }
        for ch in [Channel::Homebrew, Channel::Npm] {
            m.ienv.channel = ch;
            plan(&m.ienv, &request(None, None)).expect("plan");
        }
    });
}

#[test]
fn plan_warns_of_another_theway_copy_under_homebrew_and_npm_but_not_of_the_running_one() {
    let mut m = machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    put(&dest, &marked(" copy"));
    for (ch, manager) in [(Channel::Homebrew, "Homebrew"), (Channel::Npm, "npm")] {
        m.ienv.channel = ch;
        let planned = plan(&m.ienv, &request(None, None)).expect("plan");
        assert_eq!(planned.another_copy.as_ref(), Some(&dest));
        assert_eq!(
            another_copy_warning(&planned),
            Some(format!(
                "{} is another copy of theway, not updated by {manager}; delete it",
                shown(&dest)
            ))
        );
    }
    // The package manager's own link to the running binary.
    m.ienv.running = Some(identity(&dest, None));
    for ch in [Channel::Homebrew, Channel::Npm] {
        m.ienv.channel = ch;
        let planned = plan(&m.ienv, &request(None, None)).expect("plan");
        assert_eq!(planned.another_copy, None);
    }
    m.ienv.channel = Channel::Standalone;
    m.ienv.running = None;
    assert_eq!(
        plan(&m.ienv, &request(None, None))
            .expect("plan")
            .another_copy,
        None
    );
}

#[test]
fn uninstall_under_standalone_and_npx_ends_with_todays_line() {
    let mut m = installed_machine();
    for ch in [Channel::Standalone, Channel::Npx] {
        m.ienv.channel = ch;
        let planned = uninstall_plan(&m.ienv).expect("plan");
        assert_eq!(
            uninstall_line(&planned),
            format!(
                "Removed theway from {} and {}. {} was kept.\n",
                shown(&m.ienv.claude),
                shown(&m.ienv.install_dir.join(BINARY_NAME)),
                shown(&m.root.join("data"))
            )
        );
    }
}

#[test]
fn uninstall_under_homebrew_and_npm_names_the_package_managers_command() {
    let mut m = installed_machine();
    let exe = m.ienv.exe.clone().expect("exe");
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    let npm = |at: &str| {
        format!(
            " npm manages {at}: run npm uninstall -g @pixelfactoryio/theway, or npm uninstall @pixelfactoryio/theway in the project that installed it."
        )
    };
    for (ch, exe_at, sentence) in [
        (
            Channel::Homebrew,
            Some(exe.clone()),
            format!(
                " Homebrew manages {}: run brew uninstall theway.",
                shown(&exe)
            ),
        ),
        (
            Channel::Homebrew,
            None,
            " Homebrew manages theway: run brew uninstall theway.".to_string(),
        ),
        (Channel::Npm, Some(exe.clone()), npm(&shown(&exe))),
        (Channel::Npm, None, npm("theway")),
    ] {
        m.ienv.channel = ch;
        m.ienv.exe = exe_at;
        let planned = uninstall_plan(&m.ienv).expect("plan");
        // The copy in the install dir is not the running binary: it is removed.
        assert_eq!(
            uninstall_line(&planned),
            format!(
                "Removed theway from {} and {}. {} was kept.{sentence}\n",
                shown(&m.ienv.claude),
                shown(&dest),
                shown(&m.root.join("data"))
            )
        );
    }
}

#[test]
fn uninstall_under_homebrew_and_npm_keeps_the_install_dir_path_that_is_the_running_binary() {
    let mut m = installed_machine();
    let dest = m.ienv.install_dir.join(BINARY_NAME);
    m.ienv.running = Some(identity(&dest, None));
    for ch in [Channel::Homebrew, Channel::Npm] {
        m.ienv.channel = ch;
        let planned = uninstall_plan(&m.ienv).expect("plan");
        assert!(planned.files.is_empty());
        assert_eq!(planned.moved_aside, None);
        assert!(
            uninstall_line(&planned)
                .starts_with(&format!("Removed theway from {}. ", shown(&m.ienv.claude)))
        );
    }
    m.ienv.channel = Channel::Npm;
    let planned = uninstall_plan(&m.ienv).expect("plan");
    uninstall_apply(&planned).expect("apply");
    assert!(is_theway_file(&dest));
    // Standalone removes it, as today.
    m.ienv.channel = Channel::Standalone;
    assert_eq!(
        uninstall_plan(&m.ienv)
            .expect("plan")
            .files
            .iter()
            .map(|f| f.path.clone())
            .collect::<Vec<_>>(),
        [dest]
    );
}
