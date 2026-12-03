//! The files install writes: the plugin folder, the binary in the install dir, and the home pointer.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::assets::plugin_files;
use crate::install::disk::{dirname, occupied, remove_all};
use crate::install::{BINARY_NAME, WINDOWS};
use crate::io::{
    PathError, create_dir_all, is_file, remove_file, remove_file_force, rename, shown, sync_dir,
    temp_path, write_atomic, write_bytes, write_temp,
};

/// The plugin folders install copies into `<claude home>/skills/theway`; `home/` goes to the data home through init.
const PLUGIN_DIRS: [&str; 3] = [".claude-plugin", "commands", "workflows"];

/// Present in every theway binary and in the Node-era `dist/theway.js` and its `theway.cmd` shim: tells a copy install
/// wrote from another program named `theway`.
pub(super) static BINARY_MARKER: [u8; 39] = *b"theway-cli-binary:pixelfactoryio/theway";

/// Where `copy_plugin` moves the previous plugin before it puts the new one in place.
pub(super) fn old_plugin(home: &Path) -> PathBuf {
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
pub(super) fn copy_plugin(home: &Path, written: &mut Vec<String>) -> Result<PathBuf, PathError> {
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
pub(super) fn aside_path(dest: &Path) -> PathBuf {
    let mut name = OsString::from(dest.as_os_str());
    name.push(format!(".old-{}", std::process::id()));
    PathBuf::from(name)
}

/// Copies the binary at `source` to `dest`, executable. On Unix one rename replaces any previous copy, even a running
/// one; on Windows, where a running exe cannot be replaced, the previous copy is renamed aside first.
pub(super) fn write_binary(
    source: Option<&Path>,
    dir: &Path,
    dest: &Path,
) -> Result<(), PathError> {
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
pub(super) fn replace_aside(dest: &Path, data: &[u8], aside: &Path) -> Result<(), PathError> {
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
pub(super) fn sweep_old(dir: &Path) {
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

/// True when `path` is a regular file that holds the marker: this binary, or the Node-era copy or shim.
pub(super) fn is_theway_file(path: &Path) -> bool {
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
pub(super) struct Installed {
    pub(super) path: PathBuf,
    pub(super) label: &'static str,
}

/// The files of theway's that may be in the install dir: the binary; on Windows also the Node-era extensionless
/// copy and its `theway.cmd` shim, in that order.
pub(super) fn installed_files(dir: &Path, windows: bool) -> Vec<Installed> {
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
pub(super) fn write_pointer(path: &Path, home: &Path, custom: bool) -> Result<(), PathError> {
    if custom {
        create_dir_all(&dirname(path))?;
        write_bytes(path, format!("{}\n", shown(home)).as_bytes())
    } else {
        remove_file_force(path)
    }
}
