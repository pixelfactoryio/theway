//! The outside inputs install and uninstall read, resolved once: the user's home, the channel, `InstallEnv`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::error::CliError;
use crate::install::disk::identity;
use crate::io::{Env, HomeSource, home_from, is_file, no_home, resolve_path};
use crate::output::interactive;

/// The user's home folder, and the default data home under it.
#[derive(Clone, Debug)]
pub(super) struct UserHome {
    pub(super) dir: PathBuf,
    pub(super) default_home: PathBuf,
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
pub(super) enum Channel {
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
    pub(super) fn managed(self) -> bool {
        matches!(self, Channel::Homebrew | Channel::Npm)
    }

    /// The package manager that owns the binary, as the lines name it.
    pub(super) fn manager(self) -> &'static str {
        match self {
            Channel::Homebrew => "Homebrew",
            _ => "npm",
        }
    }
}

/// The keg folder `<…>/Cellar/theway/<version>` of a running binary whose identity is
/// `<…>/Cellar/theway/<version>/bin/theway`, compared component by component, case-sensitively.
pub(super) fn homebrew_keg(running: &Path) -> Option<PathBuf> {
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
pub(super) fn channel(var: Option<&OsStr>, running: Option<&Path>, receipt: bool) -> Channel {
    match var.and_then(OsStr::to_str) {
        Some("npx") => Channel::Npx,
        Some("npm") => Channel::Npm,
        _ if receipt && running.and_then(homebrew_keg).is_some() => Channel::Homebrew,
        _ => Channel::Standalone,
    }
}

/// Every outside input install and uninstall read, resolved once. The homes in it are resolved paths.
#[derive(Debug)]
pub(super) struct InstallEnv {
    pub(super) user: UserHome,
    /// The data home the environment names (`THEWAY_HOME`, else the pointer, else `~/.theway`), and its source.
    pub(super) home: PathBuf,
    pub(super) source: HomeSource,
    /// The home the pointer names, `~/.theway` when there is no pointer: the home of the last install.
    pub(super) recorded: PathBuf,
    /// `${CLAUDE_CONFIG_DIR:-~/.claude}`.
    pub(super) claude: PathBuf,
    /// What put the running binary on the machine.
    pub(super) channel: Channel,
    /// `${THEWAY_INSTALL_DIR:-~/.local/bin}`: where install writes the theway binary.
    pub(super) install_dir: PathBuf,
    /// The home pointer file.
    pub(super) pointer: PathBuf,
    /// The folders of `PATH`, in order, without the empty ones.
    pub(super) path_dirs: Vec<PathBuf>,
    /// The running binary, and its identity; `None` when the system cannot say where it is.
    pub(super) exe: Option<PathBuf>,
    pub(super) running: Option<PathBuf>,
    /// Whether stdin, stdout and stderr are all terminals: only then does install ask.
    pub(super) interactive: bool,
    /// The current directory relative paths are resolved against, `None` when it cannot be read.
    pub(super) cwd: Option<PathBuf>,
}

impl InstallEnv {
    /// `env` and the variables only install reads; with `Env::resolve`, the only reader of the process environment.
    #[expect(
        clippy::disallowed_methods,
        reason = "InstallEnv::resolve is where install reads the environment"
    )]
    pub(super) fn resolve(env: &Env) -> Result<InstallEnv, CliError> {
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
pub(super) fn path_dirs(path: Option<OsString>) -> Vec<PathBuf> {
    std::env::split_paths(&path.unwrap_or_default())
        .filter(|d| !d.as_os_str().is_empty())
        .collect()
}
