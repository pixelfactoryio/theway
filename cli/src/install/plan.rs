//! What install writes, decided before the first write: the request, the chosen data home, and the `Plan`.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use crate::install::apply::HOME_DIRS;
use crate::install::disk::{
    cannot_write, dirname, folders_in, identity, nearest_existing, occupied, write_check,
};
use crate::install::env::{Channel, InstallEnv, UserHome};
use crate::install::files::{installed_files, is_theway_file};
use crate::install::settings::{Settings, settings_of, with_rules};
use crate::install::{BINARY_NAME, InstallError, WINDOWS};
use crate::io::{HomeSource, is_dir, resolve_path, shown};

/// True when `path` starts with a drive letter, a colon and a backslash.
fn on_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

/// Why install must not write rules for `home` (resolved): the rules would cover far more than theway's files.
pub(super) fn unsafe_home_reason(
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

/// `value` as an absolute path: `~` and `~/<rest>` (and `~\<rest>` on Windows) under the user's home, an absolute
/// path resolved against `cwd`; anything else is an error.
pub(super) fn expand_home(value: &str, user: &Path, cwd: Option<&Path>) -> Result<PathBuf, String> {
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
    // The home step creates the home and its folders when missing; it writes no file there.
    targets.push(nearest_existing(home));
    for dir in HOME_DIRS {
        let sub = home.join(dir);
        if is_dir(&sub) {
            targets.push(sub);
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

/// What the command line asks of install: `--home`, and the home the user answered when asked.
#[derive(Default)]
pub(super) struct Request<'a> {
    pub(super) home: Option<&'a str>,
    pub(super) asked_home: Option<PathBuf>,
}

/// True when install asks where to keep the data home: a first install (the default home is not a folder) from a
/// terminal with neither `--home` nor `THEWAY_HOME` nor a pointer.
pub(super) fn asks_home(ienv: &InstallEnv, req: &Request) -> bool {
    req.home.is_none()
        && ienv.interactive
        && ienv.source == HomeSource::Default
        && !is_dir(&ienv.user.default_home)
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
pub(super) struct Plan {
    pub(super) claude: PathBuf,
    /// What put the running binary on the machine.
    pub(super) channel: Channel,
    /// Under Homebrew and npm, a theway binary in the install dir that is not the running one: it is left in place
    /// and named in a warning.
    pub(super) another_copy: Option<PathBuf>,
    /// The data home, and whether it is a custom one (not `~/.theway`).
    pub(super) home: PathBuf,
    pub(super) custom: bool,
    pub(super) dir: PathBuf,
    pub(super) dest: PathBuf,
    /// The binary to copy, and whether to copy it: not when it is already the one at `dest`.
    pub(super) source: Option<PathBuf>,
    pub(super) write_binary: bool,
    /// The Node-era copies of theway in the install dir, removed once the binary is in place.
    pub(super) node_era: Vec<PathBuf>,
    pub(super) pointer: PathBuf,
    pub(super) had_pointer: bool,
    /// Where the settings are written, and what, `None` when they hold the rules already.
    pub(super) settings_target: PathBuf,
    pub(super) settings: Option<Settings>,
}

/// Decides what install writes, or why it must not: every refusal comes before the first write. Reads the disk,
/// never writes, prompts or prints.
pub(super) fn plan(ienv: &InstallEnv, req: &Request) -> Result<Plan, InstallError> {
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
