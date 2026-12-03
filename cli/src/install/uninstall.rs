//! `theway uninstall`'s plan, its removals, and its line.

use std::path::PathBuf;

use serde_json::Value as Json;

use crate::install::disk::{
    cannot_write, dirname, folders_in, identity, occupied, remove_all, write_check,
};
use crate::install::env::{Channel, InstallEnv};
use crate::install::files::{Installed, aside_path, installed_files, is_theway_file, sweep_old};
use crate::install::settings::{Settings, rules, settings_of, write_settings};
use crate::install::{BINARY_NAME, InstallError, WINDOWS};
use crate::io::{PathError, remove_file_force, remove_if_empty, rename, shown};

/// Everything uninstall removes, decided before the first removal.
#[derive(Debug)]
pub(super) struct UninstallPlan {
    pub(super) claude: PathBuf,
    /// What put the running binary on the machine, and where the system says it is.
    pub(super) channel: Channel,
    pub(super) exe: Option<PathBuf>,
    /// The data home, which uninstall keeps.
    pub(super) home: PathBuf,
    pub(super) plugin: PathBuf,
    pub(super) had_plugin: bool,
    pub(super) dir: PathBuf,
    /// theway's own files in the install dir, in order.
    pub(super) files: Vec<Installed>,
    /// On Windows, where the running installed exe (the first of `files`) is moved, since it cannot be deleted.
    pub(super) moved_aside: Option<PathBuf>,
    pub(super) pointer: PathBuf,
    pub(super) had_pointer: bool,
    /// Where the settings are written, and what, `None` when they hold no rule of theway's.
    pub(super) settings_file: PathBuf,
    pub(super) settings: Option<Settings>,
}

/// Decides what uninstall removes, or why it must not. Reads the disk, never writes, prompts or prints.
pub(super) fn uninstall_plan(ienv: &InstallEnv) -> Result<UninstallPlan, InstallError> {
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
pub(super) fn uninstall_apply(plan: &UninstallPlan) -> Result<(), InstallError> {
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

/// The line uninstall ends with; under Homebrew and npm, it names the package manager's uninstall command.
pub(super) fn uninstall_line(plan: &UninstallPlan) -> String {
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
