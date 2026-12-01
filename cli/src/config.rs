//! A project's config: the switch of each standard, from the defaults, the global and the project `config.yaml`;
//! and `theway config`.

use std::path::{Path, PathBuf};

use crate::init::read_manifest;
use crate::io::{is_file, read_names, read_text, theway_home};
use crate::output::{error, print, warn_loud};
use crate::project::{project_dir, project_key_or_exit};
use crate::yaml_text::{Value, key_text, parse_yaml, stringify};

/// The shipped opt-in standards of `<home>/standards/`, in output order: off unless their switch is on.
const OPT_IN: [&str; 4] = [
    "core-principles.md",
    "sre.md",
    "web-development.md",
    "quality.md",
];
/// The shipped standards the commands always read by path: a global file with one of these names is never listed
/// nor switchable; `authority.md` only when `.shipped.json` lists it, else it is the user's own standard.
const CORE: [&str; 3] = ["interaction.md", "develop.md", "authority.md"];
/// The shipped convention standards the prompts read by path, the project file over the global one: never listed
/// from either folder nor switchable.
const CONVENTIONS: [&str; 2] = ["commits.md", "git-host.md"];

/// The `standards.<key>` of a standard file: its stem with `-` turned into `_`.
fn key_of(name: &str) -> String {
    name.strip_suffix(".md").unwrap_or(name).replace('-', "_")
}

/// The `standards.<key>` of the opt-in standards.
pub fn opt_in_keys() -> Vec<String> {
    OPT_IN.iter().map(|n| key_of(n)).collect()
}

/// The `standards.<key>` names that warn `cannot be switched`: the core ones (unless a project file holds one) and
/// the conventions.
fn is_fixed_key(key: &str) -> bool {
    CORE.iter()
        .chain(CONVENTIONS.iter())
        .any(|n| key_of(n) == key)
}

/// A standard a project can read: its path, its switch, whether it is a shipped opt-in one and, for a global file,
/// the path of the project file with the same name that replaces it for the phases that file applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standard {
    pub path: PathBuf,
    pub key: String,
    pub opt_in: bool,
    pub shadowed_by: Option<PathBuf>,
}

/// The names of the regular `.md` files directly in `dir`, sorted; none when it is missing.
fn md_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = read_names(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.ends_with(".md") && is_file(&dir.join(n)))
        .collect();
    names.sort();
    names
}

/// Every standard of a project before any phase filter: the global folder's files, sorted, then the project's,
/// sorted.
fn standards_of(home: &Path, key: &str) -> Vec<Standard> {
    let global_dir = home.join("standards");
    let own_dir = project_dir(home, key).join("standards");
    let project_names: Vec<String> = md_files(&own_dir)
        .into_iter()
        .filter(|n| !CONVENTIONS.contains(&n.as_str()))
        .collect();
    let shipped = read_manifest(home).unwrap_or_default();
    let mut out = Vec::new();
    for name in md_files(&global_dir) {
        let core = if name == "authority.md" {
            shipped.contains_key("standards/authority.md")
        } else {
            CORE.contains(&name.as_str())
        };
        if core || CONVENTIONS.contains(&name.as_str()) {
            continue;
        }
        let opt_in = OPT_IN.contains(&name.as_str());
        if !opt_in
            && (shipped.contains_key(&format!("standards/{name}")) || name.ends_with(".default.md"))
        {
            continue;
        }
        let shadowed_by = project_names.contains(&name).then(|| own_dir.join(&name));
        out.push(Standard {
            path: global_dir.join(&name),
            key: key_of(&name),
            opt_in,
            shadowed_by,
        });
    }
    for name in &project_names {
        out.push(Standard {
            path: own_dir.join(name),
            key: key_of(name),
            opt_in: false,
            shadowed_by: None,
        });
    }
    out
}

/// A project's config: the switch of each standard key, in output order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub standards: Vec<(String, bool)>,
}

impl Config {
    /// The config as a YAML value: `standards: {<key>: {enabled: <bool>}}`.
    pub fn to_value(&self) -> Value {
        let switches = self
            .standards
            .iter()
            .map(|(k, on)| {
                (
                    Value::Str(k.clone()),
                    Value::Map(vec![(Value::Str("enabled".into()), Value::Bool(*on))]),
                )
            })
            .collect();
        Value::Map(vec![(Value::Str("standards".into()), Value::Map(switches))])
    }
}

/// The default config of a project: the four opt-in keys in order, then the user keys sorted.
fn defaults(standards: &[Standard]) -> Config {
    let opt_in = opt_in_keys();
    let mut user: Vec<String> = Vec::new();
    for s in standards {
        if !opt_in.contains(&s.key) && !user.contains(&s.key) {
            user.push(s.key.clone());
        }
    }
    user.sort();
    let switches = opt_in
        .into_iter()
        .chain(user)
        .map(|key| {
            let holders: Vec<&Standard> = standards.iter().filter(|s| s.key == key).collect();
            let on = !holders.is_empty() && holders.iter().all(|s| !s.opt_in);
            (key, on)
        })
        .collect();
    Config {
        standards: switches,
    }
}

/// Applies one layer's map onto `config`, warning about every unknown key, invalid value or wrong shape in document
/// order.
fn apply(
    file: &str,
    layer: &[(Value, Value)],
    config: &mut Config,
    warn: &mut dyn FnMut(&str, &str),
) {
    for (raw_key, value) in layer {
        let key = key_text(raw_key);
        if key != "standards" {
            warn(file, &format!("unknown key {key}"));
        } else if let Some(entries) = value.entries() {
            apply_standards(file, entries, &mut config.standards, warn);
        } else {
            warn(file, "standards must be a map");
        }
    }
}

/// Applies a layer's `standards` map onto `switches`, warning as `apply` does.
fn apply_standards(
    file: &str,
    layer: &[(Value, Value)],
    switches: &mut [(String, bool)],
    warn: &mut dyn FnMut(&str, &str),
) {
    for (raw_key, value) in layer {
        let key = key_text(raw_key);
        let dotted = format!("standards.{key}");
        let Some(into) = switches.iter_mut().find(|(k, _)| *k == key) else {
            if is_fixed_key(&key) {
                warn(file, &format!("{dotted} cannot be switched"));
            } else {
                warn(file, &format!("{dotted} has no standard file"));
            }
            continue;
        };
        let Some(leaves) = value.entries() else {
            warn(file, &format!("{dotted} must be a map"));
            continue;
        };
        for (raw_leaf, v) in leaves {
            let leaf = key_text(raw_leaf);
            if leaf != "enabled" {
                warn(file, &format!("unknown key {dotted}.{leaf}"));
            } else if let Value::Bool(b) = v {
                into.1 = *b;
            } else {
                warn(file, &format!("{dotted}.enabled must be true or false"));
            }
        }
    }
}

/// The parsed root of `<home>/<file>`, or the error message when it cannot be read or is not valid YAML.
fn load(home: &Path, file: &str) -> Result<Value, String> {
    let text = read_text(&home.join(file)).ok_or_else(|| format!("{file}: cannot be read"))?;
    parse_yaml(&text).map_err(|e| format!("{file}: {}", e.reason))
}

/// A project's effective config and its standards before any phase filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
    pub standards: Vec<Standard>,
}

/// The effective config of a project: per key, the project file's valid value, else the global file's valid value,
/// else the default. A missing global file counts as an empty layer; every warning goes to `warn`.
pub fn effective_config(
    home: &Path,
    key: &str,
    warn: &mut dyn FnMut(&str, &str),
) -> Result<Loaded, String> {
    let own: String = PathBuf::from("projects")
        .join(key)
        .join("config.yaml")
        .to_string_lossy()
        .into_owned();
    let mut files: Vec<String> = Vec::new();
    if is_file(&home.join("config.yaml")) {
        files.push("config.yaml".to_string());
    }
    if is_file(&home.join(&own)) {
        files.push(own);
    }
    let mut roots = Vec::new();
    for file in files {
        let root = load(home, &file)?;
        roots.push((file, root));
    }

    let standards = standards_of(home, key);
    let mut config = defaults(&standards);
    for (file, root) in &roots {
        match root {
            Value::Null => {}
            Value::Map(entries) => apply(file, entries, &mut config, warn),
            _ => warn(file, "not a map"),
        }
    }
    Ok(Loaded { config, standards })
}

/// Whether a standard is on in an effective config; a key with no switch is always on.
pub fn enabled(config: &Config, key: &str) -> bool {
    config
        .standards
        .iter()
        .find(|(k, _)| k == key)
        .is_none_or(|(_, on)| *on)
}

/// A project's effective config as `theway config` loads it, its warnings sent to `warn`; or the message that stops
/// it (a missing global `config.yaml`, an unreadable or invalid file).
pub fn load_config_result(
    home: &Path,
    key: &str,
    warn: &mut dyn FnMut(&str, &str),
) -> Result<Loaded, String> {
    if !is_file(&home.join("config.yaml")) {
        return Err(format!(
            "config.yaml not found in {}; run npx --yes @pixelfactoryio/theway@latest install, then /reload-plugins",
            home.to_string_lossy()
        ));
    }
    effective_config(home, key, warn)
}

/// `theway config [--project <key>]`: the effective config of the project, as YAML on stdout.
pub fn cmd_config(over: Option<&str>) -> i32 {
    let key = match project_key_or_exit(over) {
        Ok(k) => k,
        Err(code) => return code,
    };
    match load_config_result(&theway_home(), &key, &mut warn_loud) {
        Err(e) => error(&e),
        Ok(loaded) => {
            print(&stringify(&loaded.config.to_value()));
            0
        }
    }
}
