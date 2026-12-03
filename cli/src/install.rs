//! `theway install` and `theway uninstall`: the plugin in the Claude home, the data home, the permission rules of
//! `settings.json`, the home pointer, and this binary in the install dir.
//!
//! Three layers: `InstallEnv` resolves every outside input once; `plan` and `uninstall_plan` make every refusal and
//! choice, reading the disk but never writing, prompting or printing; `apply` and `uninstall_apply` write. Only
//! `cmd_install` and `cmd_uninstall` prompt and print.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use serde_json::{Map, Value as Json};

use crate::assets::plugin_files;
use crate::commands::init::init;
use crate::config::opt_in_keys;
use crate::error::CliError;
use crate::io::{
    Env, HomeSource, PathError, create_dir_all, home_from, is_dir, is_file, no_home, normalize,
    remove_dir_all, remove_file, remove_file_force, remove_if_empty, rename, resolve_path, shown,
    sync_dir, temp_path, write_atomic, write_bytes, write_temp,
};
use crate::output::{info, interactive, print, warning};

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

/// Why install stopped when init could not write the data home: init has no path error to give.
const DATA_HOME_STOP: &str = "the data home could not be written";

/// Why install or uninstall did not finish, rendered as a `CliError` in one place (`From<InstallError>`).
#[derive(Debug)]
enum InstallError {
    /// Refused before anything was written: the whole line.
    Refused(String),
    /// The user cancelled a prompt.
    Cancelled,
    /// A write of install failed: why, the labels of what was written before it, the folder that still holds the
    /// previous plugin, and init's own error line for the data-home stop.
    Stopped {
        cause: String,
        written: Vec<String>,
        previous_plugin: Option<PathBuf>,
        init_error: Option<String>,
    },
    /// A removal of uninstall failed: why, and the labels of what was removed before it.
    UninstallStopped { cause: String, removed: Vec<String> },
}

impl From<InstallError> for CliError {
    fn from(e: InstallError) -> Self {
        match e {
            InstallError::Refused(message) => CliError::Refused(message),
            InstallError::Cancelled => CliError::Refused(CANCELLED.to_string()),
            InstallError::Stopped {
                cause,
                written,
                previous_plugin,
                init_error,
            } => {
                let done = if written.is_empty() {
                    "nothing was written".to_string()
                } else {
                    format!("already written: {}", written.join(", "))
                };
                let kept = previous_plugin
                    .map(|old| format!("; the previous plugin is in {}", shown(&old)))
                    .unwrap_or_default();
                let line = format!("install stopped: {cause}; {done}{kept}");
                match init_error {
                    // init's error line, then the stop line.
                    Some(first) => CliError::Lines {
                        errors: vec![first, line],
                        details: Vec::new(),
                    },
                    None => CliError::Message(line),
                }
            }
            InstallError::UninstallStopped { cause, removed } => {
                let done = if removed.is_empty() {
                    "nothing was removed".to_string()
                } else {
                    format!("already removed: {}", removed.join(", "))
                };
                CliError::Message(format!("uninstall stopped: {cause}; {done}"))
            }
        }
    }
}

/// The user's home folder, and the default data home under it.
#[derive(Clone, Debug)]
struct UserHome {
    dir: PathBuf,
    default_home: PathBuf,
}

impl UserHome {
    /// The user's home `Env` found, resolved; the error when it found none.
    fn find(env: &Env) -> Result<UserHome, CliError> {
        let dir = resolve_path(&home_from(env.user_home.clone())?, env.cwd_if_read());
        let default_home = dir.join(".theway");
        Ok(UserHome { dir, default_home })
    }
}

/// What put the running binary on the machine: install copies it to the install dir only for `Standalone` and `Npx`,
/// since Homebrew and npm own the binary they put on `PATH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    /// The install script, a copied binary, a local build.
    Standalone,
    /// The npm launcher run by npx.
    Npx,
    /// The launcher of a global or project-local npm install.
    Npm,
    /// A Homebrew keg.
    Homebrew,
}

impl Channel {
    /// True when the package manager owns the binary on `PATH`: install neither copies it nor checks `PATH`.
    fn managed(self) -> bool {
        matches!(self, Channel::Homebrew | Channel::Npm)
    }

    /// The package manager that owns the binary, as the lines name it.
    fn manager(self) -> &'static str {
        match self {
            Channel::Homebrew => "Homebrew",
            _ => "npm",
        }
    }
}

/// The keg folder `<…>/Cellar/theway/<version>` of a running binary whose identity is
/// `<…>/Cellar/theway/<version>/bin/theway`, compared component by component, case-sensitively.
fn homebrew_keg(running: &Path) -> Option<PathBuf> {
    let names: Vec<&OsStr> = running
        .components()
        .rev()
        .take(5)
        .map(|c| match c {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let [bin_name, bin, _version, formula, cellar] = names.as_slice() else {
        return None;
    };
    if *bin_name == "theway" && *bin == "bin" && *formula == "theway" && *cellar == "Cellar" {
        running.parent()?.parent().map(Path::to_path_buf)
    } else {
        None
    }
}

/// The channel from `THEWAY_CHANNEL`'s value `var` (`npx` or `npm`), else `Homebrew` when the running binary's
/// identity `running` is in a theway keg whose `INSTALL_RECEIPT.json` is a file (`receipt`), else `Standalone`.
fn channel(var: Option<&OsStr>, running: Option<&Path>, receipt: bool) -> Channel {
    match var.and_then(OsStr::to_str) {
        Some("npx") => Channel::Npx,
        Some("npm") => Channel::Npm,
        _ if receipt && running.and_then(homebrew_keg).is_some() => Channel::Homebrew,
        _ => Channel::Standalone,
    }
}

/// Every outside input install and uninstall read, resolved once. The homes in it are resolved paths.
#[derive(Debug)]
struct InstallEnv {
    user: UserHome,
    /// The data home the environment names (`THEWAY_HOME`, else the pointer, else `~/.theway`), and its source.
    home: PathBuf,
    source: HomeSource,
    /// The home the pointer names, `~/.theway` when there is no pointer: the home of the last install.
    recorded: PathBuf,
    /// `${CLAUDE_CONFIG_DIR:-~/.claude}`.
    claude: PathBuf,
    /// What put the running binary on the machine.
    channel: Channel,
    /// `${THEWAY_INSTALL_DIR:-~/.local/bin}`: where install writes the theway binary.
    install_dir: PathBuf,
    /// The home pointer file.
    pointer: PathBuf,
    /// The folders of `PATH`, in order, without the empty ones.
    path_dirs: Vec<PathBuf>,
    /// The running binary, and its identity; `None` when the system cannot say where it is.
    exe: Option<PathBuf>,
    running: Option<PathBuf>,
    /// Whether stdin, stdout and stderr are all terminals: only then does install ask.
    interactive: bool,
    /// The current directory relative paths are resolved against, `None` when it cannot be read.
    cwd: Option<PathBuf>,
}

impl InstallEnv {
    /// `env` and the variables only install reads; with `Env::resolve`, the only reader of the process environment.
    #[expect(
        clippy::disallowed_methods,
        reason = "InstallEnv::resolve is where install reads the environment"
    )]
    fn resolve(env: &Env) -> Result<InstallEnv, CliError> {
        let cwd = env.cwd_if_read().map(Path::to_path_buf);
        let user = UserHome::find(env)?;
        let pointer = env.pointer.clone().ok_or_else(no_home)?;
        let recorded = match &env.pointer_text {
            None => user.default_home.clone(),
            Some(named) => resolve_path(Path::new(named), cwd.as_deref()),
        };
        let exe = std::env::current_exe().ok();
        let running = exe.as_deref().map(|e| identity(e, cwd.as_deref()));
        let receipt = running
            .as_deref()
            .and_then(homebrew_keg)
            .is_some_and(|keg| is_file(&keg.join("INSTALL_RECEIPT.json")));
        let channel = channel(
            std::env::var_os("THEWAY_CHANNEL").as_deref(),
            running.as_deref(),
            receipt,
        );
        Ok(InstallEnv {
            // THEWAY_HOME and the pointer come resolved; ~/.theway is resolved here, under the resolved user home.
            home: if env.source == HomeSource::Default {
                user.default_home.clone()
            } else {
                env.home.clone()
            },
            source: env.source,
            recorded,
            claude: env
                .claude_config_dir
                .clone()
                .unwrap_or_else(|| user.dir.join(".claude")),
            channel,
            install_dir: install_dir(
                std::env::var_os("THEWAY_INSTALL_DIR"),
                &user,
                cwd.as_deref(),
            ),
            pointer,
            path_dirs: path_dirs(std::env::var_os("PATH")),
            exe,
            running,
            interactive: interactive(),
            user,
            cwd,
        })
    }
}

/// `${THEWAY_INSTALL_DIR:-~/.local/bin}`, resolved against `cwd`.
fn install_dir(var: Option<OsString>, user: &UserHome, cwd: Option<&Path>) -> PathBuf {
    let dir = var.unwrap_or_default();
    if dir.is_empty() {
        user.dir.join(".local").join("bin")
    } else {
        resolve_path(Path::new(&dir), cwd)
    }
}

/// The folders of a `PATH` value, in order, without the empty ones.
fn path_dirs(path: Option<OsString>) -> Vec<PathBuf> {
    std::env::split_paths(&path.unwrap_or_default())
        .filter(|d| !d.as_os_str().is_empty())
        .collect()
}

/// `~/.theway` when `home` is the default home, else its absolute path.
fn shown_home(home: &Path, ienv: &InstallEnv) -> String {
    if home == ienv.user.default_home {
        "~/.theway".to_string()
    } else {
        shown(home)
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
fn rule_root(home: &Path, ienv: &InstallEnv) -> String {
    let at = shown_home(home, ienv);
    if at.starts_with("~/") {
        at
    } else {
        rule_path(&at, WINDOWS)
    }
}

/// The rules that name a data home: reading it.
fn home_rules(home: &Path, ienv: &InstallEnv) -> Vec<String> {
    vec![format!("Read({}/**)", rule_root(home, ienv))]
}

/// The allow rules for a data home: the CLI on `PATH` and reading the home.
fn rules(home: &Path, ienv: &InstallEnv) -> Vec<String> {
    let mut all = vec!["Bash(theway:*)".to_string()];
    all.extend(home_rules(home, ienv));
    all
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
        _ => format!(
            "{} is not valid settings JSON; nothing was changed",
            shown(path)
        ),
    }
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

/// Whether this process may write `path` on Windows: only a file whose read-only attribute is set cannot be written;
/// a folder always can.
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

/// Where writing `path` lands: the end of its symlink chain (even a missing file), resolved against `cwd`, or why it
/// cannot be written.
fn settings_target(path: &Path, cwd: Option<&Path>) -> Result<PathBuf, String> {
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
        target = resolve_path(&dirname(&target).join(link), cwd);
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

/// Where writing the settings file at `path` lands and what it holds (`{}` when absent), or the refusal.
fn settings_of(path: &Path, cwd: Option<&Path>) -> Result<(PathBuf, Settings), InstallError> {
    let target =
        settings_target(path, cwd).map_err(|e| InstallError::Refused(cannot_write(path, &e)))?;
    match read_settings(&target) {
        SettingsRead::Settings(s) => Ok((target, s)),
        read => Err(InstallError::Refused(refuse_settings(path, &read))),
    }
}

/// Writes `settings` to `target` (a resolved settings target), keeping its mode, `0600` when new.
fn write_settings(target: &Path, settings: &Settings) -> Result<(), PathError> {
    create_dir_all(&dirname(target))?;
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
        Err(e) => Err(PathError::new(path, e)),
        Ok(m) if m.is_dir() => remove_dir_all(path),
        Ok(_) => remove_file(path),
    };
    match removed {
        Err(e) if e.error.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where `copy_plugin` moves the previous plugin before it puts the new one in place.
fn old_plugin(home: &Path) -> PathBuf {
    home.join(format!(".theway-old-{}", std::process::id()))
}

/// Writes the embedded files under `PLUGIN_DIRS` into `dir`, at their paths relative to `plugin/`.
fn write_plugin_files(dir: &Path) -> Result<(), PathError> {
    for (path, data) in plugin_files(&PLUGIN_DIRS) {
        let target = path
            .split('/')
            .fold(dir.to_path_buf(), |p, part| p.join(part));
        create_dir_all(&dirname(&target))?;
        write_bytes(&target, &data)?;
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
        create_dir_all(&skills)?;
        if dest.exists() {
            rename(&dest, &old)?;
        }
        rename(&tmp, &dest)?;
        written.push(format!("the plugin in {}", shown(&dest)));
        Ok(())
    })();
    let cleaned = remove_all(&tmp);
    placed?;
    cleaned?;
    remove_all(&old)?;
    Ok(dest)
}

/// `<dest>.old-<pid>`: where this process moves a binary that may be running.
fn aside_path(dest: &Path) -> PathBuf {
    let mut name = OsString::from(dest.as_os_str());
    name.push(format!(".old-{}", std::process::id()));
    PathBuf::from(name)
}

/// Copies the binary at `source` to `dest`, executable. On Unix one rename replaces any previous copy, even a running
/// one; on Windows, where a running exe cannot be replaced, the previous copy is renamed aside first.
fn write_binary(source: Option<&Path>, dir: &Path, dest: &Path) -> Result<(), PathError> {
    create_dir_all(dir)?;
    let exe = source.ok_or_else(|| {
        PathError::new(
            Path::new("theway"),
            std::io::Error::other("cannot find the running binary"),
        )
    })?;
    let data = fs::read(exe).map_err(|e| PathError::new(exe, e))?;
    if WINDOWS {
        replace_aside(dest, &data, &aside_path(dest))
    } else {
        write_atomic(dest, &data, Some(0o755))
    }
}

/// Puts `data` at `dest`, executable, while a process may run the file there: the new file is written beside it,
/// the old one renamed to `aside`, the new one renamed in (the old one renamed back when that fails), then the old
/// one deleted unless it is still running. A running copy left at `aside` is deleted by the next `sweep_old`.
fn replace_aside(dest: &Path, data: &[u8], aside: &Path) -> Result<(), PathError> {
    if !occupied(dest) {
        return write_atomic(dest, data, Some(0o755));
    }
    let tmp = temp_path(dest);
    if let Err(e) = write_temp(&tmp, data, Some(0o755)) {
        let _ = remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = rename(dest, aside) {
        let _ = remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = rename(&tmp, dest) {
        let _ = rename(aside, dest);
        let _ = remove_file(&tmp);
        return Err(PathError::new(dest, e.error));
    }
    if let Some(dir) = dest.parent() {
        sync_dir(dir);
    }
    // Windows refuses while that copy runs: not an error, the next sweep deletes it.
    let _ = remove_file(aside);
    Ok(())
}

/// Deletes every `<binary>.old-*` file in `dir` that a previous install or uninstall moved aside, leaving the ones
/// Windows refuses to delete because they are still running.
fn sweep_old(dir: &Path) {
    let prefix = format!("{BINARY_NAME}.old-");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(&prefix)
            && entry.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = remove_file(&entry.path());
        }
    }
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
#[derive(Debug)]
struct Installed {
    path: PathBuf,
    label: &'static str,
}

/// The files of theway's that may be in the install dir: the binary; on Windows also the Node-era extensionless
/// copy and its `theway.cmd` shim, in that order.
fn installed_files(dir: &Path, windows: bool) -> Vec<Installed> {
    let binary = Installed {
        path: dir.join(BINARY_NAME),
        label: "the theway binary",
    };
    if !windows {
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
        create_dir_all(&dirname(path))?;
        write_bytes(path, format!("{}\n", shown(home)).as_bytes())
    } else {
        remove_file_force(path)
    }
}

#[cfg(test)]
thread_local! {
    /// How many times `identity` ran on this thread.
    static IDENTITY_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a path is compared by: its physical path, else its path resolved against `cwd`; on Windows lowercased, since
/// paths there are case-insensitive.
fn identity(path: &Path, cwd: Option<&Path>) -> PathBuf {
    #[cfg(test)]
    IDENTITY_CALLS.with(|calls| calls.set(calls.get() + 1));
    let found = dunce::canonicalize(path).unwrap_or_else(|_| resolve_path(path, cwd));
    if WINDOWS {
        PathBuf::from(shown(&found).to_lowercase())
    } else {
        found
    }
}

/// The identities of the paths one run compares, each computed once, against the current directory `cwd`.
struct Identities<'a> {
    cwd: Option<&'a Path>,
    known: HashMap<PathBuf, PathBuf>,
}

impl<'a> Identities<'a> {
    fn new(cwd: Option<&'a Path>) -> Self {
        Self {
            cwd,
            known: HashMap::new(),
        }
    }

    fn of(&mut self, path: &Path) -> PathBuf {
        let cwd = self.cwd;
        self.known
            .entry(path.to_path_buf())
            .or_insert_with(|| identity(path, cwd))
            .clone()
    }
}

/// True when `path` starts with a drive letter, a colon and a backslash.
fn on_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

/// Why install must not write rules for `home` (resolved): the rules would cover far more than theway's files.
fn unsafe_home_reason(
    home: &Path,
    custom: bool,
    user: &UserHome,
    cwd: Option<&Path>,
) -> Result<(), &'static str> {
    let text = shown(home);
    // Checked before any canonicalize, so a network host is never contacted: Claude Code's rules name only drive
    // paths.
    if WINDOWS && !on_drive(&text) {
        return Err("it is not on a drive letter");
    }
    let real = identity(home, cwd);
    let user = identity(&user.dir, cwd);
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
fn is_npm_bin(dir: &Path) -> bool {
    let dir = dir.to_string_lossy();
    let parts: Vec<String> = dir
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect();
    parts.len() >= 2 && parts[parts.len() - 2] == "node_modules" && parts[parts.len() - 1] == ".bin"
}

/// The theway copy of a `PATH` folder: an executable `theway`; on Windows `theway.exe`, else `theway.cmd`.
fn copy_in(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if WINDOWS {
        &["theway.exe", "theway.cmd"]
    } else {
        &["theway"]
    };
    let found = names
        .iter()
        .map(|n| normalize(&dir.join(n)))
        .find(|p| is_file(p))?;
    access_exec(&found).ok()?;
    Some(found)
}

/// Every theway copy on `PATH` with its identity, in `PATH` order, each physical file once, outside npm's
/// `node_modules/.bin` folders, on every platform.
fn copies_on_path(dirs: &[PathBuf], ids: &mut Identities<'_>) -> Vec<(PathBuf, PathBuf)> {
    let mut seen = HashSet::new();
    let mut copies = Vec::new();
    for dir in dirs {
        if is_npm_bin(dir) {
            continue;
        }
        let Some(candidate) = copy_in(dir) else {
            continue;
        };
        let id = ids.of(&candidate);
        if seen.insert(id.clone()) {
            copies.push((candidate, id));
        }
    }
    copies
}

/// How to put `dir` on `PATH` when it is missing, and the warning when another theway comes first.
fn check_path(ienv: &InstallEnv, dir: &Path, installed: &Path) -> (Option<String>, Option<String>) {
    let cwd = ienv.cwd.as_deref();
    let mut ids = Identities::new(cwd);
    let on_path = if WINDOWS {
        let want = ids.of(dir);
        ienv.path_dirs.iter().any(|d| ids.of(d) == want)
    } else {
        ienv.path_dirs.iter().any(|d| resolve_path(d, cwd) == dir)
    };
    let at = shown(dir);
    let hint = (!on_path).then(|| {
        if WINDOWS {
            format!("Add {at} to your PATH, e.g.: $env:Path = \"{at};$env:Path\"\n")
        } else {
            format!("Add {at} to your PATH, e.g.: export PATH=\"{at}:$PATH\"\n")
        }
    });
    let copies = copies_on_path(&ienv.path_dirs, &mut ids);
    let installed_id = ids.of(installed);
    let warning = copies
        .first()
        .filter(|(_, first)| *first != installed_id)
        .map(|(first, _)| {
            let all: Vec<String> = copies.iter().map(|(c, _)| shown(c)).collect();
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
/// path resolved against `cwd`; anything else is an error.
pub fn expand_home(value: &str, user: &Path, cwd: Option<&Path>) -> Result<PathBuf, String> {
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
        return Ok(resolve_path(&user.join(rest), cwd));
    }
    if Path::new(v).has_root() {
        return Ok(resolve_path(Path::new(v), cwd));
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

/// Asks where to keep the data home; `None` when the user cancels. An empty answer is the default `~/.theway`.
fn ask_home(user: &UserHome, cwd: Option<&Path>) -> Option<PathBuf> {
    let check = user.clone();
    let check_cwd = cwd.map(Path::to_path_buf);
    let answer: String = cliclack::input("Where should theway keep its data?")
        .placeholder("~/.theway")
        .default_input("~/.theway")
        .validate(move |value: &String| -> Result<(), String> {
            let home = expand_home(value, &check.dir, check_cwd.as_deref())?;
            let custom = home != check.default_home;
            unsafe_home_reason(&home, custom, &check, check_cwd.as_deref())
                .map_err(|reason| format!("refusing {}: {reason}", shown(&home)))
        })
        .interact()
        .ok()?;
    // validate accepted it, so it expands.
    expand_home(&answer, &user.dir, cwd).ok()
}

/// Asks which opt-in standards to enable; `None` when the user cancels.
fn ask_standards() -> Option<Vec<String>> {
    let mut prompt = cliclack::multiselect("Enable opt-in standards").required(false);
    for (key, hint) in OPT_IN_HINTS {
        prompt = prompt.item(key.to_string(), key, hint);
    }
    prompt.interact().ok()
}

/// The folders and files install writes into directly, each of which must be writable before its first write;
/// `install_dir` when install writes into the install dir.
fn install_targets(
    ienv: &InstallEnv,
    home: &Path,
    custom: bool,
    install_dir: bool,
) -> Vec<PathBuf> {
    let c_home = &ienv.claude;
    let pointer = &ienv.pointer;
    let mut targets = Vec::new();
    // copy_plugin writes <c_home>/.theway-install-<pid> and moves the previous plugin out to <c_home>/.theway-old-<pid>.
    targets.push(nearest_existing(c_home));
    targets.push(nearest_existing(&c_home.join("skills")));
    targets.extend(folders_in(&c_home.join("skills").join("theway")));
    // write_binary creates the folder when missing, else writes and renames in it.
    if install_dir {
        targets.push(nearest_existing(&ienv.install_dir));
    }
    targets.push(nearest_existing(home));
    if is_dir(home) {
        // An unreadable home: init's failure is reported once the writes run.
        let mut names: Vec<String> = fs::read_dir(home)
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
        targets.push(nearest_existing(&dirname(pointer)));
        // write_pointer overwrites the file in place; a dangling link is not checked, since writing through it
        // creates its target.
        if pointer.exists() {
            targets.push(pointer.clone());
        }
    } else if occupied(pointer) {
        targets.push(dirname(pointer));
    }
    targets
}

/// The settings with the rules of `home` added and the read rules of the recorded home dropped; `None` when they
/// hold exactly those already.
fn with_rules(settings: &Settings, home: &Path, ienv: &InstallEnv) -> Option<Settings> {
    let perms = match settings.get("permissions") {
        Some(Json::Object(p)) => p.clone(),
        _ => Map::new(),
    };
    let allow = match perms.get("allow") {
        Some(Json::Array(a)) => a.clone(),
        _ => vec![],
    };
    // The rules of the previous home when the home changed.
    let current = rules(home, ienv);
    let stale: Vec<String> = home_rules(&ienv.recorded, ienv)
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

/// What the command line asks of install: `--home`, `--standards`, and the home the user answered when asked.
#[derive(Default)]
struct Request<'a> {
    home: Option<&'a str>,
    standards: Option<&'a str>,
    asked_home: Option<PathBuf>,
}

/// True when install asks where to keep the data home: a first install from a terminal with neither `--home` nor
/// `THEWAY_HOME` nor a pointer, and a valid `--standards` if any.
fn asks_home(ienv: &InstallEnv, req: &Request) -> bool {
    req.home.is_none()
        && req.standards.is_none_or(|v| parse_standards(v).is_ok())
        && ienv.interactive
        && ienv.source == HomeSource::Default
        && !ienv.user.default_home.join("config.yaml").exists()
}

/// The data home install writes to, or the refusal.
fn chosen_home(ienv: &InstallEnv, req: &Request) -> Result<PathBuf, InstallError> {
    let Some(value) = req.home else {
        // THEWAY_HOME, else the pointer: an install run without THEWAY_HOME (as a reinstall usually is) keeps the
        // recorded home.
        return Ok(req.asked_home.clone().unwrap_or_else(|| ienv.home.clone()));
    };
    let expanded = expand_home(value, &ienv.user.dir, ienv.cwd.as_deref()).map_err(|e| {
        InstallError::Refused(format!(
            "invalid --home '{value}': {e}; nothing was changed"
        ))
    })?;
    if ienv.source == HomeSource::Env && ienv.home != expanded {
        return Err(InstallError::Refused(format!(
            "--home {} and THEWAY_HOME {} differ; unset THEWAY_HOME or drop --home; nothing was changed",
            shown(&expanded),
            shown(&ienv.home)
        )));
    }
    Ok(expanded)
}

/// Everything install writes, decided before the first write.
#[derive(Debug)]
struct Plan {
    claude: PathBuf,
    /// What put the running binary on the machine.
    channel: Channel,
    /// Under Homebrew and npm, a theway binary in the install dir that is not the running one: it is left in place
    /// and named in a warning.
    another_copy: Option<PathBuf>,
    /// The data home, and whether it is a custom one (not `~/.theway`).
    home: PathBuf,
    custom: bool,
    /// The opt-in standards a new `config.yaml` turns on.
    enabled: Vec<String>,
    /// Whether to ask which opt-in standards to enable, and whether to say they are off: a first install without
    /// `--standards`, from a terminal or not.
    ask_standards: bool,
    opt_in_note: bool,
    config: PathBuf,
    dir: PathBuf,
    dest: PathBuf,
    /// The binary to copy, and whether to copy it: not when it is already the one at `dest`.
    source: Option<PathBuf>,
    write_binary: bool,
    /// The Node-era copies of theway in the install dir, removed once the binary is in place.
    node_era: Vec<PathBuf>,
    pointer: PathBuf,
    had_pointer: bool,
    /// Where the settings are written, and what, `None` when they hold the rules already.
    settings_target: PathBuf,
    settings: Option<Settings>,
}

/// Decides what install writes, or why it must not: every refusal comes before the first write. Reads the disk,
/// never writes, prompts or prints.
fn plan(ienv: &InstallEnv, req: &Request) -> Result<Plan, InstallError> {
    let enabled = match req.standards {
        Some(value) => parse_standards(value).map_err(InstallError::Refused)?,
        None => vec![],
    };
    let home = chosen_home(ienv, req)?;
    let custom = home != ienv.user.default_home;
    if let Err(reason) = unsafe_home_reason(&home, custom, &ienv.user, ienv.cwd.as_deref()) {
        return Err(InstallError::Refused(format!(
            "refusing data home {}: {reason}; set THEWAY_HOME or --home to a dedicated folder",
            shown(&home)
        )));
    }

    let (settings_target, settings) =
        settings_of(&ienv.claude.join("settings.json"), ienv.cwd.as_deref())?;

    let dir = ienv.install_dir.clone();
    let dest = dir.join(BINARY_NAME);
    let copies = !ienv.channel.managed();
    // Never replace another program that happens to be called theway: uninstall would not remove it either.
    if copies && occupied(&dest) && !is_theway_file(&dest) {
        return Err(InstallError::Refused(format!(
            "{} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder",
            shown(&dest)
        )));
    }

    let config = home.join("config.yaml");
    let first_install = !config.exists();
    if req.standards.is_some() && !first_install {
        return Err(InstallError::Refused(format!(
            "--standards applies only to a first install; {} exists, so set standards.<key>.enabled there instead; nothing was changed",
            shown(&config)
        )));
    }
    let ask_standards = first_install && req.standards.is_none() && ienv.interactive;

    let node_era: Vec<PathBuf> = installed_files(&dir, WINDOWS)
        .into_iter()
        .skip(1)
        .map(|f| f.path)
        .filter(|p| is_theway_file(p))
        .collect();
    let targets = install_targets(ienv, &home, custom, copies || !node_era.is_empty());
    if let Some((path, reason)) = write_check(&targets) {
        return Err(InstallError::Refused(cannot_write(&path, &reason)));
    }

    // The running binary is already in place: writing it over itself would fail on Windows.
    let is_running = |path: &Path| {
        ienv.running
            .as_ref()
            .is_some_and(|r| *r == identity(path, ienv.cwd.as_deref()))
    };
    let write_binary = copies && !is_running(&dest);
    // A path that is the running binary is the package manager's own link to it.
    let another_copy =
        (!copies && is_theway_file(&dest) && !is_running(&dest)).then(|| dest.clone());
    let settings = with_rules(&settings, &home, ienv);
    Ok(Plan {
        claude: ienv.claude.clone(),
        channel: ienv.channel,
        another_copy,
        custom,
        enabled,
        ask_standards,
        opt_in_note: first_install && req.standards.is_none() && !ask_standards,
        config,
        source: ienv.exe.clone(),
        write_binary,
        node_era,
        pointer: ienv.pointer.clone(),
        had_pointer: occupied(&ienv.pointer),
        settings_target,
        settings,
        dir,
        dest,
        home,
    })
}

/// What install wrote: the plugin folder.
struct Applied {
    plugin: PathBuf,
}

/// Why a write of `apply` failed.
enum Stop {
    Path(PathError),
    /// init's error line.
    DataHome(String),
}

impl From<PathError> for Stop {
    fn from(e: PathError) -> Self {
        Stop::Path(e)
    }
}

/// Writes what `plan` decided, in this order: the binary, the Node-era removals, the plugin, the data home, the
/// pointer, the settings. `out` gets the lines install prints on stdout as they come: init's progress lines and the
/// opt-in note. No rollback: a failure names what was already written.
fn apply(plan: &Plan, out: &mut dyn FnMut(&str)) -> Result<Applied, InstallError> {
    if WINDOWS {
        sweep_old(&plan.dir);
    }
    let mut written: Vec<String> = vec![];
    let steps = (|| -> Result<PathBuf, Stop> {
        if plan.write_binary {
            write_binary(plan.source.as_deref(), &plan.dir, &plan.dest)?;
            written.push(format!("the theway binary at {}", shown(&plan.dest)));
        }
        for path in &plan.node_era {
            remove_file_force(path)?;
            written.push(format!("removed the Node-era copy {}", shown(path)));
        }
        let plugin = copy_plugin(&plan.claude, &mut written)?;
        let initialized = init(&plan.home, &plan.enabled);
        out(&initialized.lines.concat());
        if let Some(e) = initialized.error {
            return Err(Stop::DataHome(e));
        }
        written.push(format!("the data home {}", shown(&plan.home)));
        if plan.opt_in_note {
            out(&format!(
                "Opt-in standards are off ({}): set standards.<key>.enabled: true in {} to enable one\n",
                opt_in_keys().join(", "),
                shown(&plan.config)
            ));
        }
        write_pointer(&plan.pointer, &plan.home, plan.custom)?;
        if plan.custom {
            written.push(format!("the home pointer {}", shown(&plan.pointer)));
        } else if plan.had_pointer {
            written.push(format!("removed the home pointer {}", shown(&plan.pointer)));
        }
        if let Some(updated) = &plan.settings {
            // The last write: it gets no label.
            write_settings(&plan.settings_target, updated)?;
        }
        Ok(plugin)
    })();
    let (cause, init_error) = match steps {
        Ok(plugin) => return Ok(Applied { plugin }),
        Err(Stop::Path(e)) => (e.to_string(), None),
        Err(Stop::DataHome(e)) => (DATA_HOME_STOP.to_string(), Some(e)),
    };
    let old = old_plugin(&plan.claude);
    Err(InstallError::Stopped {
        cause,
        written,
        previous_plugin: old.exists().then_some(old),
        init_error,
    })
}

/// `theway install [--home <path>] [--standards <keys>]`: installs the plugin, the data home, the rules and this
/// binary.
pub fn cmd_install(env: &Env, home: Option<&str>, standards: Option<&str>) -> Result<(), CliError> {
    let ienv = InstallEnv::resolve(env)?;
    let mut req = Request {
        home,
        standards,
        asked_home: None,
    };
    if asks_home(&ienv, &req) {
        req.asked_home =
            Some(ask_home(&ienv.user, ienv.cwd.as_deref()).ok_or(InstallError::Cancelled)?);
    }
    let mut plan = plan(&ienv, &req)?;
    if plan.ask_standards {
        plan.enabled = ask_standards().ok_or(InstallError::Cancelled)?;
    }
    let applied = apply(&plan, &mut |text| print(text))?;

    if !plan.channel.managed() {
        let (hint, warned) = check_path(&ienv, &plan.dir, &plan.dest);
        if let Some(hint) = hint {
            print(&hint);
        }
        if let Some(w) = warned {
            warning(&w);
        }
    }
    if let Some(w) = another_copy_warning(&plan) {
        warning(&w);
    }
    print(&install_line(&plan, &applied.plugin));
    Ok(())
}

/// The warning that names a theway binary in the install dir that Homebrew or npm does not update.
fn another_copy_warning(plan: &Plan) -> Option<String> {
    plan.another_copy.as_ref().map(|path| {
        format!(
            "{} is another copy of theway, not updated by {}; delete it",
            shown(path),
            plan.channel.manager()
        )
    })
}

/// The line install ends with: the binary is named only when install copied it.
fn install_line(plan: &Plan, plugin: &Path) -> String {
    let binary = if plan.channel.managed() {
        String::new()
    } else {
        format!(", {}", shown(&plan.dest))
    };
    format!(
        "Installed theway {} to {} (theway@skills-dir){binary} and {}. Start a new Claude Code session or run /reload-plugins.\n",
        env!("THEWAY_VERSION"),
        shown(plugin),
        shown(&plan.home)
    )
}

/// Everything uninstall removes, decided before the first removal.
#[derive(Debug)]
struct UninstallPlan {
    claude: PathBuf,
    /// What put the running binary on the machine, and where the system says it is.
    channel: Channel,
    exe: Option<PathBuf>,
    /// The data home, which uninstall keeps.
    home: PathBuf,
    plugin: PathBuf,
    had_plugin: bool,
    dir: PathBuf,
    /// theway's own files in the install dir, in order.
    files: Vec<Installed>,
    /// On Windows, where the running installed exe (the first of `files`) is moved, since it cannot be deleted.
    moved_aside: Option<PathBuf>,
    pointer: PathBuf,
    had_pointer: bool,
    /// Where the settings are written, and what, `None` when they hold no rule of theway's.
    settings_file: PathBuf,
    settings: Option<Settings>,
}

/// Decides what uninstall removes, or why it must not. Reads the disk, never writes, prompts or prints.
fn uninstall_plan(ienv: &InstallEnv) -> Result<UninstallPlan, InstallError> {
    // Every home theway may have rules for: the resolved one, the one the pointer names, and ~/.theway.
    let mut homes: Vec<&PathBuf> = vec![];
    for h in [&ienv.home, &ienv.recorded, &ienv.user.default_home] {
        if !homes.contains(&h) {
            homes.push(h);
        }
    }
    let settings_path = ienv.claude.join("settings.json");
    let mut settings_file = settings_path.clone();
    let mut settings: Option<Settings> = None;
    if occupied(&settings_path) {
        let (target, read) = settings_of(&settings_path, ienv.cwd.as_deref())?;
        settings_file = target;
        if settings_path.exists() {
            settings = Some(read);
        }
    }
    let settings = settings.and_then(|mut s| {
        let Some(Json::Array(allow)) = s.get("permissions").and_then(|p| p.get("allow")) else {
            return None;
        };
        let drop: Vec<String> = homes.iter().flat_map(|h| rules(h, ienv)).collect();
        let kept: Vec<Json> = allow
            .iter()
            .filter(|r| !matches!(r, Json::String(t) if drop.contains(t)))
            .cloned()
            .collect();
        if kept.len() == allow.len() {
            return None;
        }
        if let Some(Json::Object(perms)) = s.get_mut("permissions") {
            perms.insert("allow".to_string(), Json::Array(kept));
        }
        Some(s)
    });

    let plugin = ienv.claude.join("skills").join("theway");
    let had_plugin = occupied(&plugin);
    let dir = ienv.install_dir.clone();
    // Only theway's own files are removed, never another program that happens to be called theway, nor, under
    // Homebrew and npm, the package manager's link to the running binary.
    let files: Vec<Installed> = installed_files(&dir, WINDOWS)
        .into_iter()
        .filter(|f| is_theway_file(&f.path))
        .filter(|f| {
            !ienv.channel.managed()
                || ienv
                    .running
                    .as_ref()
                    .is_none_or(|r| *r != identity(&f.path, ienv.cwd.as_deref()))
        })
        .collect();
    // Windows does not delete a running exe, but renames it: uninstall run from the installed copy moves it aside.
    let exe = dir.join(BINARY_NAME);
    let moved_aside = (WINDOWS
        && files.first().is_some_and(|f| f.path == exe)
        && ienv
            .running
            .as_ref()
            .is_some_and(|r| *r == identity(&exe, ienv.cwd.as_deref())))
    .then(|| aside_path(&exe));
    let had_pointer = occupied(&ienv.pointer);
    let mut targets: Vec<PathBuf> = vec![];
    if had_plugin {
        targets.push(ienv.claude.join("skills"));
        targets.extend(folders_in(&plugin));
    }
    if !files.is_empty() {
        targets.push(dir.clone());
    }
    if had_pointer {
        targets.push(dirname(&ienv.pointer));
    }
    if let Some((path, reason)) = write_check(&targets) {
        return Err(InstallError::Refused(cannot_write(&path, &reason)));
    }
    Ok(UninstallPlan {
        claude: ienv.claude.clone(),
        channel: ienv.channel,
        exe: ienv.exe.clone(),
        home: ienv.home.clone(),
        plugin,
        had_plugin,
        dir,
        files,
        moved_aside,
        pointer: ienv.pointer.clone(),
        had_pointer,
        settings_file,
        settings,
    })
}

/// Removes what `uninstall_plan` decided, in this order: the plugin, theway's files in the install dir, the pointer,
/// the rules. No rollback: a failure names what was already removed.
fn uninstall_apply(plan: &UninstallPlan) -> Result<(), InstallError> {
    if WINDOWS {
        sweep_old(&plan.dir);
    }
    let mut gone: Vec<String> = vec![];
    let steps = (|| -> Result<(), PathError> {
        remove_all(&plan.plugin)?;
        if plan.had_plugin {
            gone.push(format!("the plugin in {}", shown(&plan.plugin)));
        }
        for (i, f) in plan.files.iter().enumerate() {
            match &plan.moved_aside {
                Some(aside) if i == 0 => rename(&f.path, aside)?,
                _ => remove_file_force(&f.path)?,
            }
            gone.push(format!("{} at {}", f.label, shown(&f.path)));
        }
        remove_file_force(&plan.pointer)?;
        remove_if_empty(&dirname(&plan.pointer));
        if plan.had_pointer {
            gone.push(format!("the home pointer {}", shown(&plan.pointer)));
        }
        if let Some(settings) = &plan.settings {
            // The last write: it gets no label.
            write_settings(&plan.settings_file, settings)?;
        }
        Ok(())
    })();
    steps.map_err(|e| InstallError::UninstallStopped {
        cause: e.to_string(),
        removed: gone,
    })
}

/// `theway uninstall`: removes the plugin, the binary, the pointer and the rules, and keeps the data home.
pub fn cmd_uninstall(env: &Env) -> Result<(), CliError> {
    let ienv = InstallEnv::resolve(env)?;
    let plan = uninstall_plan(&ienv)?;
    uninstall_apply(&plan)?;
    print(&uninstall_line(&plan));
    if let (Some(aside), Some(exe)) = (&plan.moved_aside, plan.files.first()) {
        info(&format!(
            "{} is still running; it was moved to {} and is deleted by the next install, or by hand once it exits",
            shown(&exe.path),
            shown(aside)
        ));
    }
    Ok(())
}

/// The line uninstall ends with; under Homebrew and npm, it names the package manager's uninstall command.
fn uninstall_line(plan: &UninstallPlan) -> String {
    let bin: String = plan
        .files
        .iter()
        .map(|f| format!(" and {}", shown(&f.path)))
        .collect();
    let exe = plan
        .exe
        .as_deref()
        .map_or_else(|| "theway".to_string(), shown);
    let manager = match plan.channel {
        Channel::Homebrew => format!(" Homebrew manages {exe}: run brew uninstall theway."),
        Channel::Npm => format!(
            " npm manages {exe}: run npm uninstall -g @pixelfactoryio/theway, or npm uninstall @pixelfactoryio/theway in the project that installed it."
        ),
        Channel::Standalone | Channel::Npx => String::new(),
    };
    format!(
        "Removed theway from {}{bin}. {} was kept.{manager}\n",
        shown(&plan.claude),
        shown(&plan.home)
    )
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;
