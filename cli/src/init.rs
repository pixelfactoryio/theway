//! The data home install writes: the shipped config, standards, templates, workflows and prompts, and the manifest of
//! their versions. `resolve` reads the home once into a `Snapshot`, `plan` decides every write and progress line from
//! it without I/O, and `apply` performs them in order.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use yaml_edit::{YamlFile, YamlNode};

use crate::assets::{MANIFEST, Manifest, manifest_text, read_manifest, shipped, shipped_names};
use crate::io::{
    PathError, create_dir_all, is_dir, remove_file, remove_file_force, shown, write_atomic,
};
use crate::language::parse_prompt_file;
use crate::language_schema::VERSION;
use crate::store::files::sha256;
use crate::yaml_text::{Value, parse_yaml};

/// A shipped folder, relative to the plugin's `home/` and to the data home, with the extension of its files and, for
/// a folder shared with the user's own files, the noun a kept file becomes one of.
struct ShippedDir {
    dir: &'static str,
    ext: &'static str,
    shared: Option<&'static str>,
}

const SHIPPED_DIRS: [ShippedDir; 4] = [
    ShippedDir {
        dir: "standards",
        ext: ".md",
        shared: Some("standards"),
    },
    ShippedDir {
        dir: "templates",
        ext: ".md",
        shared: None,
    },
    ShippedDir {
        dir: "workflows",
        ext: ".yaml",
        shared: Some("workflows"),
    },
    ShippedDir {
        dir: "prompts",
        ext: ".md",
        shared: Some("prompts"),
    },
];

/// True when a workflow file's text parses as a map whose `version` is the current one.
fn is_current_version(text: &str) -> bool {
    matches!(parse_yaml(text), Ok(root @ Value::Map(_)) if matches!(root.get("version"), Some(Value::Str(v)) if v == VERSION))
}

/// The line that follows "Kept your edited <dir>/<name>" when the kept file will no longer work: a workflow that is
/// not the current version, or a prompt with no header whose shipped version has one; else `None`.
fn stale_kept(dir: &str, name: &str, current: &[u8], shipped: &[u8]) -> Option<String> {
    if dir == "workflows" && !is_current_version(&String::from_utf8_lossy(current)) {
        let stem = name.strip_suffix(".yaml").unwrap_or(name);
        return Some(format!(
            "workflows/{name} is not a {VERSION} file, so theway does not read it: rewrite it from workflows/{stem}.default.yaml"
        ));
    }
    if dir == "prompts"
        && parse_prompt_file(&String::from_utf8_lossy(current))
            .header
            .is_none()
        && parse_prompt_file(&String::from_utf8_lossy(shipped))
            .header
            .is_some()
    {
        let stem = name.strip_suffix(".md").unwrap_or(name);
        return Some(format!(
            "prompts/{name} has no header, so the workflows that use it fail: merge your edits into prompts/{stem}.default.md and replace it"
        ));
    }
    None
}

/// The `.default.<ext>` name of the shipped file `name`: the shipped version written next to a kept one.
fn default_name(name: &str, ext: &str) -> String {
    let stem = name.strip_suffix(ext).unwrap_or(name);
    format!("{stem}.default{ext}")
}

/// The files the previous manifest lists under `<dir>/` whose name `names` does not hold: the files theway stopped
/// shipping, with their recorded hash, by path relative to the home.
fn retired<'a>(
    previous: Option<&'a Manifest>,
    dir: &str,
    names: &'a [String],
) -> impl Iterator<Item = (&'a String, &'a String)> {
    let prefix = format!("{dir}/");
    previous.into_iter().flatten().filter(move |(rel, _)| {
        rel.strip_prefix(&prefix)
            .is_some_and(|name| !names.iter().any(|n| n == name))
    })
}

/// What `init` reads of the data home, once, before it writes anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub home: PathBuf,
    /// The previous install's manifest, `None` when it is missing, unreadable or invalid.
    pub manifest: Option<Manifest>,
    /// The entries `plan` looks at that exist, by path relative to the home, with their bytes when it reads them:
    /// `config.yaml`, each shipped destination, each file the manifest lists that theway no longer ships, and for a
    /// template its `<rel>.bak` (bytes `None` when it cannot be read) and the `<rel>.bak.<n>` names taken.
    pub files: BTreeMap<String, Option<Vec<u8>>>,
    /// The `.default.<ext>` entries of each shared folder, by folder, with whether each is a regular file.
    pub defaults: BTreeMap<String, Vec<(String, bool)>>,
}

/// The bytes of the file at `path`, the error naming it when it cannot be read.
fn read(path: &Path) -> Result<Vec<u8>, PathError> {
    fs::read(path).map_err(|e| PathError::new(path, e))
}

/// Reads what `plan` decides on: whether `config.yaml` exists, the manifest, the bytes of every shipped destination,
/// a template's backups, the bytes of every file theway no longer ships, and the `.default.<ext>` entries of each
/// shared folder. A shipped folder that is not a folder has no entry. The error names a file or folder that exists
/// and cannot be read.
pub fn resolve(home: &Path) -> Result<Snapshot, PathError> {
    let mut snap = Snapshot {
        home: home.to_path_buf(),
        manifest: read_manifest(home),
        ..Snapshot::default()
    };
    if home.join("config.yaml").exists() {
        snap.files.insert("config.yaml".to_string(), None);
    }
    for ShippedDir { dir, ext, shared } in &SHIPPED_DIRS {
        let names = shipped_names(dir, ext);
        for name in &names {
            let rel = format!("{dir}/{name}");
            let dst = home.join(&rel);
            if !dst.exists() {
                continue;
            }
            snap.files.insert(rel.clone(), Some(read(&dst)?));
            let bak = format!("{rel}.bak");
            if shared.is_none() && home.join(&bak).exists() {
                snap.files
                    .insert(bak.clone(), fs::read(home.join(&bak)).ok());
                for n in 1.. {
                    let taken = format!("{bak}.{n}");
                    if !home.join(&taken).exists() {
                        break;
                    }
                    snap.files.insert(taken, None);
                }
            }
        }
        if shared.is_none() {
            continue;
        }
        for (rel, _) in retired(snap.manifest.as_ref(), dir, &names) {
            let path = home.join(rel);
            if path.exists() {
                let bytes = read(&path)?;
                snap.files.insert(rel.clone(), Some(bytes));
            }
        }
        let folder = home.join(dir);
        if !is_dir(&folder) {
            continue;
        }
        let suffix = format!(".default{ext}");
        let mut defaults = Vec::new();
        for entry in fs::read_dir(&folder).map_err(|e| PathError::new(&folder, e))? {
            let entry = entry.map_err(|e| PathError::new(&folder, e))?;
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.ends_with(&suffix) {
                let is_file = entry.file_type().is_ok_and(|t| t.is_file());
                defaults.push((file, is_file));
            }
        }
        defaults.sort();
        snap.defaults.insert(dir.to_string(), defaults);
    }
    Ok(snap)
}

/// One write `apply` performs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Creates the folder and every missing one above it.
    CreateDir(PathBuf),
    /// Writes the file atomically.
    Write(PathBuf, Vec<u8>),
    /// Removes the file; nothing there is an error.
    Remove(PathBuf),
    /// Removes the file when there is one; a folder is an error.
    RemoveIfAny(PathBuf),
}

/// One step of the plan: a write, or a progress line (with its newline) printed once the writes before it are done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Op(Op),
    Line(String),
}

/// The plan being built, and the home as the steps so far leave it.
struct Planner<'a> {
    snap: &'a Snapshot,
    steps: Vec<Step>,
    written: BTreeMap<String, Vec<u8>>,
    removed: BTreeSet<String>,
}

impl Planner<'_> {
    fn path(&self, rel: &str) -> PathBuf {
        self.snap.home.join(rel)
    }

    /// Whether something is at `rel` once the steps so far are done.
    fn present(&self, rel: &str) -> bool {
        self.written.contains_key(rel)
            || (self.snap.files.contains_key(rel) && !self.removed.contains(rel))
    }

    /// The bytes at `rel` once the steps so far are done; `None` when absent or unreadable.
    fn bytes(&self, rel: &str) -> Option<&[u8]> {
        if let Some(b) = self.written.get(rel) {
            return Some(b);
        }
        if self.removed.contains(rel) {
            return None;
        }
        self.snap.files.get(rel)?.as_deref()
    }

    fn line(&mut self, text: String) {
        self.steps.push(Step::Line(text));
    }

    fn create_dir(&mut self, rel: &str) {
        let path = if rel.is_empty() {
            self.snap.home.clone()
        } else {
            self.path(rel)
        };
        self.steps.push(Step::Op(Op::CreateDir(path)));
    }

    fn write(&mut self, rel: &str, data: &[u8]) {
        self.removed.remove(rel);
        self.written.insert(rel.to_string(), data.to_vec());
        self.steps
            .push(Step::Op(Op::Write(self.path(rel), data.to_vec())));
    }

    fn remove(&mut self, rel: &str, strict: bool) {
        self.written.remove(rel);
        self.removed.insert(rel.to_string());
        let path = self.path(rel);
        self.steps.push(Step::Op(if strict {
            Op::Remove(path)
        } else {
            Op::RemoveIfAny(path)
        }));
    }

    /// `<rel>.bak` when it is free or already holds `current`, else the first free `<rel>.bak.<n>`.
    fn backup_path(&self, rel: &str, current: &[u8]) -> String {
        let bak = format!("{rel}.bak");
        if !self.present(&bak) || self.bytes(&bak) == Some(current) {
            return bak;
        }
        (1..)
            .map(|n| format!("{bak}.{n}"))
            .find(|name| !self.present(name))
            .unwrap_or(bak)
    }

    /// The steps of one shipped file: a file the user has not edited is updated, an edited one is kept and the
    /// shipped version goes next to it as `<stem>.default.<ext>`. Returns whether the manifest records it.
    fn shipped_file(&mut self, sd: &ShippedDir, name: &str) -> bool {
        let ShippedDir { dir, ext, shared } = sd;
        let previous = self.snap.manifest.as_ref();
        let rel = format!("{dir}/{name}");
        let shipped = shipped(&rel);
        let old = previous.and_then(|p| p.get(&rel)).map(String::as_str);
        let sibling = format!("{dir}/{}", default_name(name, ext));
        let mut remove_sibling = true;
        let mut record = true;
        match self.bytes(&rel).map(<[u8]>::to_vec) {
            None => self.write(&rel, &shipped),
            Some(current) if current == shipped => {}
            Some(current) => {
                if old.is_some_and(|h| sha256(&current) == h) {
                    self.write(&rel, &shipped);
                } else if old.is_some()
                    || (shared.is_some() && previous.is_none() && rel != "standards/authority.md")
                {
                    // Without a manifest, an `authority.md` is the user's own: theway first shipped it long after
                    // `.shipped.json`.
                    remove_sibling = false;
                    self.write(&sibling, &shipped);
                    self.line(format!(
                        "Kept your edited {rel} (shipped version: {sibling})\n"
                    ));
                    if let Some(stale) = stale_kept(dir, name, &current, &shipped) {
                        self.line(format!("{stale}\n"));
                    }
                    if (*dir == "standards" || *dir == "prompts")
                        && String::from_utf8_lossy(&current).contains("tasks.md")
                    {
                        self.line(format!(
                            "{rel} still names tasks.md: theway now keeps tasks in change.yaml; compare it with {sibling}\n"
                        ));
                    }
                } else if shared.is_some() {
                    remove_sibling = false;
                    record = false;
                    self.write(&sibling, &shipped);
                    self.line(format!(
                        "Kept your {rel}: theway now ships a file with that name (its version: {sibling})\n"
                    ));
                } else {
                    remove_sibling = false;
                    let bak = self.backup_path(&rel, &current);
                    self.write(&bak, &current);
                    self.write(&rel, &shipped);
                    self.line(format!(
                        "Replaced {rel}; your previous version is in {bak}\n"
                    ));
                }
            }
        }
        if remove_sibling {
            self.remove(&sibling, false);
        }
        record
    }

    /// The steps that retire the files theway stopped shipping under the shared folder `dir`: a file that is gone is
    /// passed over, an unedited one is removed, an edited one is kept with `Kept your edited <rel>: <why>`.
    fn retire(&mut self, dir: &str, names: &[String], noun: &str) {
        let why = format!("theway no longer ships it, so it is now one of your {noun}");
        let listed: Vec<(String, String)> = retired(self.snap.manifest.as_ref(), dir, names)
            .map(|(rel, hash)| (rel.clone(), hash.clone()))
            .collect();
        for (rel, hash) in listed {
            let Some(current) = self.bytes(&rel).map(sha256) else {
                continue;
            };
            if hash == current {
                self.remove(&rel, true);
                self.line(format!("Removed {rel}: theway no longer ships it\n"));
            } else {
                self.line(format!("Kept your edited {rel}: {why}\n"));
            }
        }
    }

    /// The steps that remove each orphan `.default.<ext>` regular file of the shared folder `dir`: one whose shipped
    /// file theway no longer ships.
    fn sweep(&mut self, dir: &str, ext: &str, names: &[String]) {
        let suffix = format!(".default{ext}");
        let prefix = format!("{dir}/");
        let mut entries: BTreeMap<String, bool> = BTreeMap::new();
        for (file, is_file) in self.snap.defaults.get(dir).into_iter().flatten() {
            if !self.removed.contains(&format!("{prefix}{file}")) {
                entries.insert(file.clone(), *is_file);
            }
        }
        for rel in self.written.keys() {
            if let Some(file) = rel.strip_prefix(&prefix)
                && !file.contains('/')
                && file.ends_with(&suffix)
            {
                entries.insert(file.to_string(), true);
            }
        }
        for (file, is_file) in entries {
            let Some(stem) = file.strip_suffix(&suffix) else {
                continue;
            };
            if is_file && !names.iter().any(|n| *n == format!("{stem}{ext}")) {
                self.remove(&format!("{prefix}{file}"), false);
            }
        }
    }
}

/// Decides every write and progress line of `init` from `snap`, in order: the home, `config.default.yaml`, a new
/// `config.yaml` with the `enabled` standards on (an existing one kept), then the standards, templates, workflows and
/// prompts as `Planner::shipped_file` says. `standards/`, `workflows/` and `prompts/` are shared with the user's own
/// files: a file theway stops shipping is removed when unedited, and an orphan `.default.<ext>` copy is removed.
/// Last come the manifest and `Initialized <home>`. The home it simulates is the snapshot with the plan's own writes
/// and removals, never the disk.
pub fn plan(snap: &Snapshot, enabled: &[String]) -> Vec<Step> {
    let mut p = Planner {
        snap,
        steps: Vec::new(),
        written: BTreeMap::new(),
        removed: BTreeSet::new(),
    };
    p.create_dir("");
    let config = shipped("config.yaml");
    p.write("config.default.yaml", &config);
    if p.present("config.yaml") {
        p.line("Kept existing config.yaml (shipped defaults: config.default.yaml)\n".to_string());
    } else if enabled.is_empty() {
        p.write("config.yaml", &config);
    } else {
        let text = enable_standards(&String::from_utf8_lossy(&config), enabled);
        p.write("config.yaml", text.as_bytes());
    }
    let mut manifest = Manifest::new();
    for sd in &SHIPPED_DIRS {
        p.create_dir(sd.dir);
        let names = shipped_names(sd.dir, sd.ext);
        for name in &names {
            if p.shipped_file(sd, name) {
                let rel = format!("{}/{name}", sd.dir);
                manifest.insert(rel.clone(), sha256(&shipped(&rel)));
            }
        }
        if let Some(noun) = sd.shared {
            p.retire(sd.dir, &names, noun);
            p.sweep(sd.dir, sd.ext, &names);
        }
    }
    p.write(MANIFEST, manifest_text(&manifest).as_bytes());
    p.line(format!("Initialized {}\n", shown(&snap.home)));
    p.steps
}

/// Performs `op`.
fn run(op: &Op) -> Result<(), PathError> {
    match op {
        Op::CreateDir(path) => create_dir_all(path),
        Op::Write(path, data) => write_atomic(path, data, None),
        Op::Remove(path) => remove_file(path),
        Op::RemoveIfAny(path) => remove_file_force(path),
    }
}

/// Performs the steps in order, collecting each progress line once the writes before it are done; the first write
/// that fails stops it, with its error after the lines collected so far.
pub fn apply(steps: &[Step]) -> Initialized {
    let mut lines = Vec::new();
    for step in steps {
        match step {
            Step::Line(line) => lines.push(line.clone()),
            Step::Op(op) => {
                if let Err(e) = run(op) {
                    return Initialized {
                        lines,
                        error: Some(e.to_string()),
                    };
                }
            }
        }
    }
    Initialized { lines, error: None }
}

/// The shipped config text with `standards.<key>.enabled` set to `true` for each key in `enabled` that has it, every
/// other byte kept.
fn enable_standards(text: &str, enabled: &[String]) -> String {
    let standards = YamlFile::from_str(text).ok().and_then(|file| {
        let map = file.document()?.as_mapping()?.get_mapping("standards")?;
        Some((file, map))
    });
    let Some((file, standards)) = standards else {
        return text.to_string();
    };
    for key in enabled {
        if let Some(YamlNode::Scalar(s)) = standards
            .get_mapping(key.as_str())
            .and_then(|m| m.get("enabled"))
        {
            s.set_value("true");
        }
    }
    file.to_string()
}

/// What `init` did: its progress lines, each with its newline, and the error that stopped it, after the lines
/// written before it.
pub struct Initialized {
    pub lines: Vec<String>,
    pub error: Option<String>,
}

/// Copies the shipped config, standards, templates, workflows and prompts of the embedded plugin into `home`; a new
/// `config.yaml` has the `enabled` standards on. A home that cannot be read is the error, with no line.
pub fn init(home: &Path, enabled: &[String]) -> Initialized {
    match resolve(home) {
        Ok(snap) => apply(&plan(&snap, enabled)),
        Err(e) => Initialized {
            lines: Vec::new(),
            error: Some(e.to_string()),
        },
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;
