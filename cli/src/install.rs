//! `theway install` and `theway uninstall`: the plugin in the Claude home, the data home, the permission rules of
//! `settings.json`, the home pointer, and this binary in the install dir.

use std::collections::HashSet;
use std::fs;
use std::io::IsTerminal;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use serde_json::{Map, Value as Json};

use crate::assets::Plugin;
use crate::config::opt_in_keys;
use crate::error::CliError;
use crate::init::init;
use crate::io::{
    Env, HomeSource, PathError, home_dir, is_dir, is_file, normalize, pointer_path, read_pointer,
    remove_if_empty, resolve_path, shown, write_atomic,
};
use crate::output::{info, print, warning};
use crate::project::without_verbatim;

/// The plugin folders install copies into `<claude home>/skills/theway`; `home/` goes to the data home through init.
const PLUGIN_DIRS: [&str; 3] = [".claude-plugin", "commands", "workflows"];

/// Present in every theway binary and in the Node-era `dist/theway.js` and its `theway.cmd` shim: tells a copy install
/// wrote from another program named `theway`.
pub static BINARY_MARKER: [u8; 39] = *b"theway-cli-binary:pixelfactoryio/theway";

const WINDOWS: bool = cfg!(windows);

/// The name of the binary in the install dir.
const BINARY_NAME: &str = if WINDOWS { "theway.exe" } else { "theway" };

/// The opt-in standards' descriptions, in the order of the opt-in keys: the comment above each key in the shipped
/// `config.yaml`.
pub const OPT_IN_HINTS: [(&str, &str); 4] = [
    (
        "core_principles",
        "Architecture philosophy (simplicity, security, pragmatic technology)",
    ),
    (
        "sre",
        "SRE operational excellence (reliability, observability, automation)",
    ),
    (
        "web_development",
        "Frontend, API and backend standards with web performance targets",
    ),
    (
        "quality",
        "Testing, deployment, monitoring and security expectations",
    ),
];

const CANCELLED: &str = "install cancelled; nothing was changed";

fn version() -> &'static str {
    env!("THEWAY_VERSION")
}

/// The user's home folder, and the default data home under it.
#[derive(Clone)]
struct UserHome {
    dir: PathBuf,
    default_home: PathBuf,
}

impl UserHome {
    fn find() -> Result<UserHome, CliError> {
        let dir = home_dir()?;
        let default_home = dir.join(".theway");
        Ok(UserHome { dir, default_home })
    }
}

/// `${CLAUDE_CONFIG_DIR:-~/.claude}`, the variable trimmed.
fn claude_home(user: &UserHome) -> PathBuf {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").unwrap_or_default();
    let dir = dir.to_string_lossy();
    let dir = dir.trim();
    if dir.is_empty() {
        user.dir.join(".claude")
    } else {
        PathBuf::from(dir)
    }
}

/// `${THEWAY_INSTALL_DIR:-~/.local/bin}`: where install writes the theway binary.
fn install_dir(user: &UserHome) -> PathBuf {
    let dir = std::env::var_os("THEWAY_INSTALL_DIR").unwrap_or_default();
    if dir.is_empty() {
        user.dir.join(".local").join("bin")
    } else {
        resolve_path(Path::new(&dir))
    }
}

/// `~/.theway` when `home` is the default home, else its absolute path.
fn shown_home(home: &Path, user: &UserHome) -> String {
    let home = resolve_path(home);
    if home == resolve_path(&user.default_home) {
        "~/.theway".to_string()
    } else {
        shown(&home)
    }
}

/// An absolute path as a permission-rule path: `/<abs>` (`//data/tw`); on Windows, Claude Code's POSIX form of a
/// drive path, `//<drive>/<rest>` (`C:\Users\a\theway` is `//c/Users/a/theway`).
pub fn rule_path(abs: &str, windows: bool) -> String {
    if !windows {
        return format!("/{abs}");
    }
    let mut chars = abs.chars();
    let drive = chars
        .next()
        .map(|c| c.to_lowercase().collect::<String>())
        .unwrap_or_default();
    chars.next();
    format!("//{drive}{}", chars.as_str().replace('\\', "/"))
}

/// `<home>` as a permission-rule root: `~/.theway`, or `rule_path` of a custom home.
fn rule_root(home: &Path, user: &UserHome) -> String {
    let at = shown_home(home, user);
    if at.starts_with("~/") {
        at
    } else {
        rule_path(&at, WINDOWS)
    }
}

/// The rules that name a data home: reading it.
fn home_rules(home: &Path, user: &UserHome) -> Vec<String> {
    vec![format!("Read({}/**)", rule_root(home, user))]
}

/// The allow rules for a data home: the CLI on `PATH` and reading the home.
fn rules(home: &Path, user: &UserHome) -> Vec<String> {
    let mut all = vec!["Bash(theway:*)".to_string()];
    all.extend(home_rules(home, user));
    all
}

/// The home the pointer names, `~/.theway` when there is no pointer: the home of the last install.
fn recorded_home(user: &UserHome) -> Result<PathBuf, CliError> {
    let pointer = read_pointer()?;
    Ok(if pointer.is_empty() {
        user.default_home.clone()
    } else {
        resolve_path(Path::new(&pointer))
    })
}

type Settings = Map<String, Json>;

/// A settings file as read: its settings (`{}` when absent), not valid settings JSON, or why it cannot be read.
enum SettingsRead {
    Settings(Settings),
    Invalid,
    Unreadable(String),
}

fn read_settings(path: &Path) -> SettingsRead {
    if !path.exists() {
        return SettingsRead::Settings(Settings::new());
    }
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return SettingsRead::Unreadable(e.to_string()),
    };
    let Ok(Json::Object(data)) = serde_json::from_str::<Json>(&text) else {
        return SettingsRead::Invalid;
    };
    match data.get("permissions") {
        None => {}
        Some(Json::Object(perms)) => {
            if perms.get("allow").is_some_and(|a| !a.is_array()) {
                return SettingsRead::Invalid;
            }
        }
        Some(_) => return SettingsRead::Invalid,
    }
    SettingsRead::Settings(data)
}

/// Why the settings file at `path` cannot be used, before anything was written.
fn refuse_settings(path: &Path, read: &SettingsRead) -> String {
    match read {
        SettingsRead::Unreadable(reason) => {
            format!("cannot read {}: {reason}; nothing was changed", shown(path))
        }
        _ => invalid_settings(path),
    }
}

fn invalid_settings(path: &Path) -> String {
    format!(
        "{} is not valid settings JSON; nothing was changed",
        shown(path)
    )
}

/// The parent of `path`, `path` itself for a root.
fn dirname(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => path.to_path_buf(),
    }
}

/// `path` when it exists, else its closest existing ancestor: the folder a recursive mkdir under `path` writes into.
fn nearest_existing(path: &Path) -> PathBuf {
    let mut dir = path.to_path_buf();
    while !dir.exists() && dirname(&dir) != dir {
        dir = dirname(&dir);
    }
    dir
}

/// `dir` and every folder below it, without following links, none when `dir` is not a folder: removing or moving
/// `dir` writes into each.
fn folders_in(dir: &Path) -> Vec<PathBuf> {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let mut found = vec![dir.to_path_buf()];
    // An unreadable folder: the write check on it reports it.
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                found.extend(folders_in(&entry.path()));
            }
        }
    }
    found
}

/// Whether this process may write `path`, as `access(path, W_OK)` answers.
#[cfg(unix)]
fn access_write(path: &Path) -> std::io::Result<()> {
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK).map_err(std::io::Error::from)
}

/// Whether this process may write `path`, as Node answers on Windows: only a file whose read-only attribute is set
/// cannot be written; a folder always can.
#[cfg(not(unix))]
fn access_write(path: &Path) -> std::io::Result<()> {
    let meta = fs::metadata(path)?;
    if meta.is_file() && meta.permissions().readonly() {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

/// Whether this process may run `path`, as `access(path, X_OK)` answers; always on Windows.
#[cfg(unix)]
fn access_exec(path: &Path) -> std::io::Result<()> {
    rustix::fs::access(path, rustix::fs::Access::EXEC_OK).map_err(std::io::Error::from)
}

#[cfg(not(unix))]
fn access_exec(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The first of `paths` that cannot be written, with the reason, or `None` when every one can.
fn write_check(paths: &[PathBuf]) -> Option<(PathBuf, String)> {
    let mut seen = HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        if let Err(e) = access_write(path) {
            return Some((path.clone(), e.to_string()));
        }
    }
    None
}

/// Where writing `path` lands: the end of its symlink chain (even a missing file), or why it cannot be written.
fn settings_target(path: &Path) -> Result<PathBuf, String> {
    let mut target = path.to_path_buf();
    let mut seen = HashSet::new();
    // A missing file ends the chain.
    while let Ok(meta) = fs::symlink_metadata(&target) {
        if !meta.file_type().is_symlink() {
            break;
        }
        if seen.contains(&target) || seen.len() >= 40 {
            return Err("it is a symlink loop".to_string());
        }
        seen.insert(target.clone());
        let Ok(link) = fs::read_link(&target) else {
            break;
        };
        target = resolve_path(&dirname(&target).join(link));
    }
    // write_settings creates the missing folders, so the nearest existing one must be writable.
    let dir = nearest_existing(&dirname(&target));
    if access_write(&dir).is_err() {
        return Err(format!("{} is not writable", shown(&dir)));
    }
    Ok(target)
}

fn cannot_write(path: &Path, reason: &str) -> String {
    format!(
        "cannot write {}: {reason}; nothing was changed",
        shown(path)
    )
}

/// Writes `settings` to `target` (a resolved settings target), keeping its mode, `0600` when new.
fn write_settings(target: &Path, settings: &Settings) -> Result<(), PathError> {
    let dir = dirname(target);
    fs::create_dir_all(&dir).map_err(|e| PathError::new(&dir, e))?;
    let mode = if target.exists() {
        file_mode(target)?
    } else {
        0o600
    };
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(settings).unwrap_or_default()
    );
    write_atomic(target, text.as_bytes(), Some(mode))
}

#[cfg(unix)]
fn file_mode(path: &Path) -> Result<u32, PathError> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o777)
        .map_err(|e| PathError::new(path, e))
}

#[cfg(not(unix))]
fn file_mode(_path: &Path) -> Result<u32, PathError> {
    Ok(0o600)
}

/// Removes whatever is at `path`, a folder with its contents; nothing there is not an error.
fn remove_all(path: &Path) -> Result<(), PathError> {
    let removed = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    };
    match removed {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(PathError::new(path, e)),
        _ => Ok(()),
    }
}

/// Removes the file at `path`; nothing there is not an error, a folder is.
fn remove_file_force(path: &Path) -> Result<(), PathError> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(PathError::new(path, e)),
        _ => Ok(()),
    }
}

/// Where `copy_plugin` moves the previous plugin before it puts the new one in place.
fn old_plugin(home: &Path) -> PathBuf {
    home.join(format!(".theway-old-{}", std::process::id()))
}

/// Writes the embedded files under `PLUGIN_DIRS` into `dir`, at their paths relative to `plugin/`.
fn write_plugin_files(dir: &Path) -> Result<(), PathError> {
    for path in Plugin::iter() {
        let Some(top) = path.split('/').next() else {
            continue;
        };
        if !PLUGIN_DIRS.contains(&top) {
            continue;
        }
        let Some(file) = Plugin::get(&path) else {
            continue;
        };
        let target = path
            .split('/')
            .fold(dir.to_path_buf(), |p, part| p.join(part));
        let parent = dirname(&target);
        fs::create_dir_all(&parent).map_err(|e| PathError::new(&parent, e))?;
        fs::write(&target, &file.data).map_err(|e| PathError::new(&target, e))?;
    }
    Ok(())
}

/// Replaces `<home>/skills/theway` with the embedded plugin, adding its label to `written` once the new folder is in
/// place.
fn copy_plugin(home: &Path, written: &mut Vec<String>) -> Result<PathBuf, PathError> {
    let tmp = home.join(format!(".theway-install-{}", std::process::id()));
    let old = old_plugin(home);
    let skills = home.join("skills");
    let dest = skills.join("theway");
    remove_all(&tmp)?;
    let placed = (|| {
        write_plugin_files(&tmp)?;
        fs::create_dir_all(&skills).map_err(|e| PathError::new(&skills, e))?;
        if dest.exists() {
            fs::rename(&dest, &old).map_err(|e| PathError::new(&dest, e))?;
        }
        fs::rename(&tmp, &dest).map_err(|e| PathError::new(&tmp, e))?;
        written.push(format!("the plugin in {}", shown(&dest)));
        Ok(())
    })();
    let cleaned = remove_all(&tmp);
    placed?;
    cleaned?;
    remove_all(&old)?;
    Ok(dest)
}

/// Copies this binary to `dest`, executable, replacing any previous copy in one rename.
fn write_binary(dir: &Path, dest: &Path) -> Result<(), PathError> {
    fs::create_dir_all(dir).map_err(|e| PathError::new(dir, e))?;
    let exe = std::env::current_exe().map_err(|e| PathError::new(Path::new("theway"), e))?;
    let data = fs::read(&exe).map_err(|e| PathError::new(&exe, e))?;
    write_atomic(dest, &data, Some(0o755))
}

/// True when something (a file, a folder, a link, even a broken one) is at `path`.
fn occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// True when `path` is a regular file that holds the marker: this binary, or the Node-era copy or shim.
fn is_theway_file(path: &Path) -> bool {
    if !is_file(path) {
        return false;
    }
    let Ok(data) = fs::read(path) else {
        return false;
    };
    // Through black_box, the marker stays in the optimized binary, which holds it as its own mark.
    let needle: &[u8] = std::hint::black_box(&BINARY_MARKER);
    data.windows(needle.len()).any(|w| w == needle)
}

/// A file of theway's in the install dir: where it is and how a removal or stop line names it.
struct Installed {
    path: PathBuf,
    label: &'static str,
}

/// The files of theway's that may be in the install dir: the binary; on Windows also the Node-era extensionless
/// copy and its `theway.cmd` shim, in that order.
fn installed_files(dir: &Path) -> Vec<Installed> {
    let binary = Installed {
        path: dir.join(BINARY_NAME),
        label: "the theway binary",
    };
    if !WINDOWS {
        return vec![binary];
    }
    vec![
        binary,
        Installed {
            path: dir.join("theway"),
            label: "the theway binary",
        },
        Installed {
            path: dir.join("theway.cmd"),
            label: "the theway shim",
        },
    ]
}

/// Writes the pointer at `path` to `home` for a custom home, removes it for the default home.
fn write_pointer(path: &Path, home: &Path, custom: bool) -> Result<(), PathError> {
    if custom {
        let dir = dirname(path);
        fs::create_dir_all(&dir).map_err(|e| PathError::new(&dir, e))?;
        fs::write(path, format!("{}\n", shown(home))).map_err(|e| PathError::new(path, e))
    } else {
        remove_file_force(path)
    }
}

/// What a path is compared by: its physical path, else its resolved path; on Windows lowercased, since paths there
/// are case-insensitive.
fn identity(path: &Path) -> PathBuf {
    let found = match fs::canonicalize(path) {
        Ok(p) => without_verbatim(p),
        Err(_) => resolve_path(path),
    };
    if WINDOWS {
        PathBuf::from(shown(&found).to_lowercase())
    } else {
        found
    }
}

/// The identity of the running binary, `None` when the system cannot say where it is.
fn running() -> Option<PathBuf> {
    std::env::current_exe().ok().map(|p| identity(&p))
}

/// True when `path` starts with a drive letter, a colon and a backslash.
fn on_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

/// Why install must not write rules for `t_home`: the rules would cover far more than theway's files.
fn unsafe_home_reason(t_home: &Path, custom: bool, user: &UserHome) -> Result<(), &'static str> {
    let home = resolve_path(t_home);
    let text = shown(&home);
    // Checked before any canonicalize, so a network host is never contacted: Claude Code's rules name only drive
    // paths.
    if WINDOWS && !on_drive(&text) {
        return Err("it is not on a drive letter");
    }
    let real = identity(&home);
    let user = identity(&user.dir);
    let below = format!("{}{MAIN_SEPARATOR}", shown(&real));
    if real == user || shown(&user).starts_with(&below) || real.parent().is_none() {
        return Err("it is your home folder or one of its parents");
    }
    // The default home goes into the rules as the literal ~/.theway, whatever $HOME holds.
    if custom && text.contains(['*', '?', '[', ']', '{', '}', '\n', '\r']) {
        return Err("it contains a glob character or a line break");
    }
    Ok(())
}

/// True when `dir` is an npm `node_modules/.bin` folder, where npm puts its local and npx shims.
fn is_npm_bin(dir: &str) -> bool {
    let parts: Vec<String> = dir
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect();
    parts.len() >= 2 && parts[parts.len() - 2] == "node_modules" && parts[parts.len() - 1] == ".bin"
}

/// The folders of `PATH`, in order, without the empty ones.
fn path_dirs() -> Vec<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let delimiter = if WINDOWS { ';' } else { ':' };
    path.to_string_lossy()
        .split(delimiter)
        .filter(|d| !d.is_empty())
        .map(str::to_string)
        .collect()
}

/// The theway copy of a `PATH` folder: an executable `theway`; on Windows `theway.exe`, else `theway.cmd`.
fn copy_in(dir: &str) -> Option<PathBuf> {
    let names: &[&str] = if WINDOWS {
        &["theway.exe", "theway.cmd"]
    } else {
        &["theway"]
    };
    let found = names
        .iter()
        .map(|n| normalize(&Path::new(dir).join(n)))
        .find(|p| is_file(p))?;
    access_exec(&found).ok()?;
    Some(found)
}

/// Every theway copy on `PATH`, in `PATH` order, each physical file once; on Windows outside npm's
/// `node_modules\.bin` folders.
fn copies_on_path() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut copies = Vec::new();
    for dir in path_dirs() {
        if WINDOWS && is_npm_bin(&dir) {
            continue;
        }
        let Some(candidate) = copy_in(&dir) else {
            continue;
        };
        if seen.insert(identity(&candidate)) {
            copies.push(candidate);
        }
    }
    copies
}

/// How to put `dir` on `PATH` when it is missing, and the warning when another theway comes first.
fn check_path(dir: &Path, installed: &Path) -> (Option<String>, Option<String>) {
    let dirs = path_dirs();
    let on_path = if WINDOWS {
        dirs.iter().any(|d| identity(Path::new(d)) == identity(dir))
    } else {
        dirs.iter().any(|d| resolve_path(Path::new(d)) == dir)
    };
    let at = shown(dir);
    let hint = (!on_path).then(|| {
        if WINDOWS {
            format!("Add {at} to your PATH, e.g.: $env:Path = \"{at};$env:Path\"\n")
        } else {
            format!("Add {at} to your PATH, e.g.: export PATH=\"{at}:$PATH\"\n")
        }
    });
    let copies = copies_on_path();
    let warning = copies
        .first()
        .filter(|first| identity(first) != identity(installed))
        .map(|first| {
            let all: Vec<String> = copies.iter().map(|c| shown(c)).collect();
            format!(
                "{} comes before {} on PATH, so the commands run it; theway copies on PATH: {}",
                shown(first),
                shown(installed),
                all.join(", ")
            )
        });
    (hint, warning)
}

/// `value` as an absolute path: `~` and `~/<rest>` (and `~\<rest>` on Windows) under the user's home, an absolute
/// path resolved; anything else is an error.
pub fn expand_home(value: &str, user: &Path) -> Result<PathBuf, String> {
    let v = value.trim();
    if v.is_empty() {
        return Err("must not be empty".to_string());
    }
    if v == "~" {
        return Ok(user.to_path_buf());
    }
    if let Some(rest) = v
        .strip_prefix("~/")
        .or_else(|| v.strip_prefix("~\\").filter(|_| WINDOWS))
    {
        return Ok(resolve_path(&user.join(rest)));
    }
    if Path::new(v).has_root() {
        return Ok(resolve_path(Path::new(v)));
    }
    Err("must be an absolute path or start with ~/".to_string())
}

/// The opt-in keys `--standards` names, none for `none`, or the line install fails with.
fn parse_standards(value: &str) -> Result<Vec<String>, String> {
    if value == "none" {
        return Ok(vec![]);
    }
    let keys = opt_in_keys();
    let elements: Vec<&str> = value.split(',').collect();
    let unknown = |element: &str| {
        format!(
            "unknown standard '{element}' in --standards; valid: {}, or none",
            keys.join(", ")
        )
    };
    if let Some(e) = elements
        .iter()
        .find(|e| **e != "none" && !keys.iter().any(|k| k == *e))
    {
        return Err(unknown(e));
    }
    if !elements.contains(&"none") {
        return Ok(elements.iter().map(|e| e.to_string()).collect());
    }
    if elements.iter().any(|e| *e != "none") {
        return Err("--standards none cannot be combined with other standards".to_string());
    }
    Err(unknown("none"))
}

/// True when stdin, stdout and stderr are all terminals: only then does install ask. The prompts draw on stderr.
fn interactive() -> bool {
    std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
}

/// Asks where to keep the data home; `None` when the user cancels.
fn ask_home(user: &UserHome) -> Option<PathBuf> {
    let check = user.clone();
    let answer: String = cliclack::input("Where should theway keep its data?")
        .placeholder("~/.theway")
        .default_input("~/.theway")
        .validate(move |value: &String| -> Result<(), String> {
            if value.trim().is_empty() {
                return Ok(());
            }
            let home = expand_home(value, &check.dir)?;
            let custom = home != resolve_path(&check.default_home);
            unsafe_home_reason(&home, custom, &check)
                .map_err(|reason| format!("refusing {}: {reason}", shown(&home)))
        })
        .interact()
        .ok()?;
    let value = if answer.trim().is_empty() {
        "~/.theway"
    } else {
        answer.as_str()
    };
    // validate accepted it, so it expands.
    expand_home(value, &user.dir).ok()
}

/// Asks which opt-in standards to enable; `None` when the user cancels.
fn ask_standards() -> Option<Vec<String>> {
    let mut prompt = cliclack::multiselect("Enable opt-in standards").required(false);
    for (key, hint) in OPT_IN_HINTS {
        prompt = prompt.item(key.to_string(), key, hint);
    }
    prompt.interact().ok()
}

/// The folders and files install writes into directly, each of which must be writable before its first write.
fn install_targets(
    c_home: &Path,
    t_home: &Path,
    dir: &Path,
    pointer: PathBuf,
    custom: bool,
) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    // copy_plugin writes <c_home>/.theway-install-<pid> and moves the previous plugin out to <c_home>/.theway-old-<pid>.
    targets.push(nearest_existing(c_home));
    targets.push(nearest_existing(&c_home.join("skills")));
    targets.extend(folders_in(&c_home.join("skills").join("theway")));
    // write_binary creates the folder when missing, else writes and renames in it.
    targets.push(nearest_existing(dir));
    let home = resolve_path(t_home);
    targets.push(nearest_existing(&home));
    if is_dir(&home) {
        // An unreadable home: init's failure is reported once the writes run.
        let mut names: Vec<String> = fs::read_dir(&home)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            let sub = home.join(&name);
            if is_dir(&sub) {
                targets.push(sub);
            }
        }
        let defaults = home.join("config.default.yaml");
        if defaults.exists() {
            targets.push(defaults);
        }
    }
    if custom {
        targets.push(nearest_existing(&dirname(&pointer)));
        // write_pointer overwrites the file in place; a dangling link is not checked, since writing through it
        // creates its target.
        if pointer.exists() {
            targets.push(pointer);
        }
    } else if occupied(&pointer) {
        targets.push(dirname(&pointer));
    }
    targets
}

/// The settings with the rules of `t_home` added and the read rules of `previous` dropped; `None` when they hold
/// exactly those already.
fn with_rules(
    settings: &Settings,
    t_home: &Path,
    previous: &Path,
    user: &UserHome,
) -> Option<Settings> {
    let perms = match settings.get("permissions") {
        Some(Json::Object(p)) => p.clone(),
        _ => Map::new(),
    };
    let allow = match perms.get("allow") {
        Some(Json::Array(a)) => a.clone(),
        _ => vec![],
    };
    // The rules of the previous home when the home changed.
    let current = rules(t_home, user);
    let stale: Vec<String> = home_rules(previous, user)
        .into_iter()
        .filter(|r| !current.contains(r))
        .collect();
    let kept: Vec<Json> = allow
        .iter()
        .filter(|r| !matches!(r, Json::String(s) if stale.contains(s)))
        .cloned()
        .collect();
    let missing: Vec<Json> = current
        .iter()
        .filter(|r| !kept.iter().any(|k| matches!(k, Json::String(s) if s == *r)))
        .map(|r| Json::String(r.clone()))
        .collect();
    if missing.is_empty() && kept.len() == allow.len() {
        return None;
    }
    let mut perms = perms;
    perms.insert(
        "allow".to_string(),
        Json::Array(kept.into_iter().chain(missing).collect()),
    );
    let mut settings = settings.clone();
    settings.insert("permissions".to_string(), Json::Object(perms));
    Some(settings)
}

/// The data home install writes to, or the error that stops it.
fn chosen_home(env: &Env, home: Option<&str>, user: &UserHome) -> Result<PathBuf, CliError> {
    if let Some(value) = home {
        let expanded = expand_home(value, &user.dir).map_err(|e| {
            CliError::Refused(format!(
                "invalid --home '{value}': {e}; nothing was changed"
            ))
        })?;
        let theway_home = std::env::var_os("THEWAY_HOME").unwrap_or_default();
        if !theway_home.is_empty() && resolve_path(Path::new(&theway_home)) != expanded {
            return Err(CliError::Refused(format!(
                "--home {} and THEWAY_HOME {} differ; unset THEWAY_HOME or drop --home; nothing was changed",
                shown(&expanded),
                shown(&resolve_path(Path::new(&theway_home)))
            )));
        }
        return Ok(expanded);
    }
    // THEWAY_HOME, else the pointer: an install run without THEWAY_HOME (as a reinstall usually is) keeps the
    // recorded home.
    let never_installed =
        env.source == HomeSource::Default && !user.default_home.join("config.yaml").exists();
    if never_installed && interactive() {
        return ask_home(user).ok_or_else(|| CliError::Refused(CANCELLED.to_string()));
    }
    Ok(env.home.clone())
}

/// `theway install [--home <path>] [--standards <keys>]`: installs the plugin, the data home, the rules and this
/// binary.
pub fn cmd_install(env: &Env, home: Option<&str>, standards: Option<&str>) -> Result<(), CliError> {
    let mut enabled: Vec<String> = vec![];
    if let Some(value) = standards {
        enabled = parse_standards(value).map_err(CliError::Message)?;
    }

    let user = UserHome::find()?;
    let c_home = claude_home(&user);
    let t_home = chosen_home(env, home, &user)?;
    let previous = recorded_home(&user)?;
    let custom = t_home != resolve_path(&user.default_home);
    let dir = install_dir(&user);
    let dest = dir.join(BINARY_NAME);
    let settings_path = c_home.join("settings.json");
    let pointer = pointer_path()?;

    if let Err(reason) = unsafe_home_reason(&t_home, custom, &user) {
        return Err(CliError::Refused(format!(
            "refusing data home {}: {reason}; set THEWAY_HOME or --home to a dedicated folder",
            shown(&resolve_path(&t_home))
        )));
    }

    let target = settings_target(&settings_path)
        .map_err(|e| CliError::Refused(cannot_write(&settings_path, &e)))?;
    let settings = match read_settings(&target) {
        SettingsRead::Settings(s) => s,
        read => return Err(CliError::Refused(refuse_settings(&settings_path, &read))),
    };

    // Never replace another program that happens to be called theway: uninstall would not remove it either.
    if occupied(&dest) && !is_theway_file(&dest) {
        return Err(CliError::Refused(format!(
            "{} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder",
            shown(&dest)
        )));
    }

    let config = resolve_path(&t_home).join("config.yaml");
    let first_install = !config.exists();
    if standards.is_some() && !first_install {
        return Err(CliError::Refused(format!(
            "--standards applies only to a first install; {} exists, so set standards.<key>.enabled there instead; nothing was changed",
            shown(&config)
        )));
    }
    let asked = first_install && standards.is_none() && interactive();
    if asked {
        enabled = ask_standards().ok_or_else(|| CliError::Refused(CANCELLED.to_string()))?;
    }

    if let Some((path, reason)) = write_check(&install_targets(
        &c_home,
        &t_home,
        &dir,
        pointer.clone(),
        custom,
    )) {
        return Err(CliError::Refused(cannot_write(&path, &reason)));
    }

    // No rollback: a failure from here on names what was already written.
    let mut written: Vec<String> = vec![];
    let stopped = |message: &str, written: &[String]| -> String {
        let done = if written.is_empty() {
            "nothing was written".to_string()
        } else {
            format!("already written: {}", written.join(", "))
        };
        let old = old_plugin(&c_home);
        let kept = if old.exists() {
            format!("; the previous plugin is in {}", shown(&old))
        } else {
            String::new()
        };
        format!("install stopped: {message}; {done}{kept}")
    };
    let steps = (|| -> Result<Result<PathBuf, CliError>, PathError> {
        let plugin = copy_plugin(&c_home, &mut written)?;
        // The running binary is already in place: writing it over itself would fail on Windows.
        if running().is_none_or(|r| r != identity(&dest)) {
            write_binary(&dir, &dest)?;
            written.push(format!("the theway binary at {}", shown(&dest)));
        }
        for node_era in installed_files(&dir).iter().skip(1) {
            if is_theway_file(&node_era.path) {
                remove_file_force(&node_era.path)?;
                written.push(format!(
                    "removed the Node-era copy {}",
                    shown(&node_era.path)
                ));
            }
        }
        // init's progress lines, then its error, then the stop line.
        let initialized = init(&t_home, &enabled);
        print(&initialized.lines.concat());
        if let Some(e) = initialized.error {
            return Ok(Err(CliError::Lines {
                errors: vec![e, stopped("the data home could not be written", &written)],
                details: Vec::new(),
            }));
        }
        written.push(format!("the data home {}", shown(&t_home)));
        if first_install && standards.is_none() && !asked {
            print(&format!(
                "Opt-in standards are off ({}): set standards.<key>.enabled: true in {} to enable one\n",
                opt_in_keys().join(", "),
                shown(&config)
            ));
        }
        let had_pointer = occupied(&pointer);
        write_pointer(&pointer, &t_home, custom)?;
        if custom {
            written.push(format!("the home pointer {}", shown(&pointer)));
        } else if had_pointer {
            written.push(format!("removed the home pointer {}", shown(&pointer)));
        }
        if let Some(updated) = with_rules(&settings, &t_home, &previous, &user) {
            // The last write: it gets no label.
            write_settings(&target, &updated)?;
        }
        Ok(Ok(plugin))
    })();
    let plugin = match steps {
        Ok(result) => result?,
        Err(e) => {
            return Err(CliError::Message(stopped(&e.to_string(), &written)));
        }
    };

    let (hint, warned) = check_path(&dir, &dest);
    if let Some(hint) = hint {
        print(&hint);
    }
    if let Some(w) = warned {
        warning(&w);
    }
    print(&format!(
        "Installed theway {} to {} (theway@skills-dir), {} and {}. Start a new Claude Code session or run /reload-plugins.\n",
        version(),
        shown(&plugin),
        shown(&dest),
        shown(&t_home)
    ));
    Ok(())
}

/// `theway uninstall`: removes the plugin, the binary, the pointer and the rules, and keeps the data home.
pub fn cmd_uninstall(env: &Env) -> Result<(), CliError> {
    let user = UserHome::find()?;
    let c_home = claude_home(&user);
    let t_home = env.home.clone();
    // Every home theway may have rules for: the resolved one, the one the pointer names, and ~/.theway.
    let mut homes: Vec<PathBuf> = vec![];
    for h in [
        t_home.clone(),
        recorded_home(&user)?,
        user.default_home.clone(),
    ] {
        if !homes.contains(&h) {
            homes.push(h);
        }
    }
    let settings_path = c_home.join("settings.json");
    let mut settings_file = settings_path.clone();
    if occupied(&settings_path) {
        settings_file = settings_target(&settings_path)
            .map_err(|e| CliError::Refused(cannot_write(&settings_path, &e)))?;
    }
    let mut settings: Option<Settings> = None;
    if settings_path.exists() {
        match read_settings(&settings_file) {
            SettingsRead::Settings(s) => settings = Some(s),
            read => return Err(CliError::Refused(refuse_settings(&settings_path, &read))),
        }
    }

    let plugin = c_home.join("skills").join("theway");
    let had_plugin = occupied(&plugin);
    let dir = install_dir(&user);
    // Windows does not delete a running exe: uninstall run from the installed copy keeps it.
    let exe = dir.join(BINARY_NAME);
    let kept_exe = WINDOWS && running().is_some_and(|r| r == identity(&exe));
    // Only theway's own files are removed, never another program that happens to be called theway.
    let removed: Vec<Installed> = installed_files(&dir)
        .into_iter()
        .filter(|f| !(kept_exe && f.path == exe) && is_theway_file(&f.path))
        .collect();
    let pointer = pointer_path()?;
    let had_pointer = occupied(&pointer);
    let mut targets: Vec<PathBuf> = vec![];
    if had_plugin {
        targets.push(c_home.join("skills"));
        targets.extend(folders_in(&plugin));
    }
    if !removed.is_empty() {
        targets.push(dir.clone());
    }
    if had_pointer {
        targets.push(dirname(&pointer));
    }
    if let Some((path, reason)) = write_check(&targets) {
        return Err(CliError::Refused(cannot_write(&path, &reason)));
    }

    // No rollback: a failure from here on names what was already removed.
    let mut gone: Vec<String> = vec![];
    let steps = (|| -> Result<(), PathError> {
        remove_all(&plugin)?;
        if had_plugin {
            gone.push(format!("the plugin in {}", shown(&plugin)));
        }
        for f in &removed {
            remove_file_force(&f.path)?;
            gone.push(format!("{} at {}", f.label, shown(&f.path)));
        }
        remove_file_force(&pointer)?;
        remove_if_empty(&dirname(&pointer));
        if had_pointer {
            gone.push(format!("the home pointer {}", shown(&pointer)));
        }
        let allow = match settings
            .as_ref()
            .and_then(|s| s.get("permissions"))
            .and_then(|p| p.get("allow"))
        {
            Some(Json::Array(a)) => Some(a.clone()),
            _ => None,
        };
        if let (Some(mut s), Some(allow)) = (settings, allow) {
            let drop: Vec<String> = homes.iter().flat_map(|h| rules(h, &user)).collect();
            let kept: Vec<Json> = allow
                .iter()
                .filter(|r| !matches!(r, Json::String(t) if drop.contains(t)))
                .cloned()
                .collect();
            if kept.len() != allow.len() {
                if let Some(Json::Object(perms)) = s.get_mut("permissions") {
                    perms.insert("allow".to_string(), Json::Array(kept));
                }
                // The last write: it gets no label.
                write_settings(&settings_file, &s)?;
            }
        }
        Ok(())
    })();
    if let Err(e) = steps {
        let done = if gone.is_empty() {
            "nothing was removed".to_string()
        } else {
            format!("already removed: {}", gone.join(", "))
        };
        return Err(CliError::Message(format!("uninstall stopped: {e}; {done}")));
    }

    let bin: String = removed
        .iter()
        .map(|f| format!(" and {}", shown(&f.path)))
        .collect();
    print(&format!(
        "Removed theway from {}{bin}. {} was kept.\n",
        shown(&c_home),
        shown(&t_home)
    ));
    if kept_exe {
        info(&format!(
            "{} is running and was kept; delete it by hand",
            shown(&exe)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
