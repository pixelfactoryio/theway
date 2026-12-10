//! One step of a workflow file, checked: its prompt, its inputs, its runs, and its `on-fail`.

use indexmap::IndexMap;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::error::CliError;
use crate::ids::{Kind, ProjectKey, StepFileName};
use crate::io::{Overlay, is_dir, is_file, read_text_in, shown};
use crate::language::prompt::{Decl, PromptHeader, model_of, parse_prompt_file};
use crate::language::rule;
use crate::language::schema::{
    Matrix, ON_FAIL_KEYS, REF, RemoteRef, RunsOn, STEP_KEYS, is_param, matrix_of, prompt_ref,
    prompt_uses, remote_prompt_ref, step_runs_on,
};
use crate::lock::cache::{commit_dir, is_cached};
use crate::lock::file::{Lock, Pin, read_lock};
use crate::lock::refs::RepoRef;
use crate::step_files::{file_of, searched};
use crate::text::escaped;
use crate::yaml::text::{Value, key_text, scalar_text};

/// The references of `text`, in order: their kind and name.
fn refs_of(text: &str) -> Vec<(String, String)> {
    REF.captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// A prompt a workflow names by `uses` or `on-fail`, read and checked.
#[derive(Clone, Debug)]
pub(super) struct Prompt {
    /// The `uses` as written for a remote prompt, `prompts/<name>.md` for a local one.
    pub(super) uses: String,
    /// The name its labels use: the prompt's name, or the remote file's name without `.md`.
    pub(super) name: String,
    pub(super) file: PathBuf,
    /// The folder of the remote prompt's repository, `None` for a prompt of the project or the home.
    pub(super) root: Option<PathBuf>,
    pub(super) header: PromptHeader,
    pub(super) body: String,
}

/// What a workflow's check needs: where to look, the file's relative path, its inputs, the prompts read so far and the
/// lock once read.
pub(super) struct Ctx<'a> {
    pub(super) home: &'a Path,
    /// The project, or `None` for the global context (the global folders only).
    pub(super) key: Option<&'a ProjectKey>,
    pub(super) overlay: Option<&'a Overlay>,
    pub(super) rel: String,
    pub(super) inputs: IndexMap<String, Decl>,
    pub(super) prompts: HashMap<PathBuf, Option<Rc<Prompt>>>,
    /// `<home>/lock.yaml`, read at the first remote `uses`, and the entries that hold a folder read so far.
    pub(super) lock: LockSlot,
    /// The folder of the repository the workflow was read from, `None` for a workflow of the project or the home: a
    /// `prompts/<name>.md` is then read from it only.
    pub(super) repo: Option<PathBuf>,
}

/// The refs a check meets on their first use: given to a check, it collects each ref the lock does not hold and each
/// locked commit the cache lost, for the caller to lock before it checks again, and it holds the error lines of the
/// refs whose lock failed, which the check gives at each of their uses. The check itself fetches and writes nothing.
/// Its clones share one record.
#[derive(Clone, Debug, Default)]
pub struct FirstUse(Rc<RefCell<Met>>);

/// The record of a `FirstUse`.
#[derive(Debug, Default)]
struct Met {
    /// The refs to lock, by key, in the order first read.
    wanting: IndexMap<String, RepoRef>,
    /// The error lines of each key whose lock failed.
    failed: HashMap<String, Vec<String>>,
}

impl FirstUse {
    /// The refs the checks since the last call found not locked, or locked to a commit missing from the cache, in
    /// the order first read; none whose lock failed.
    pub fn take_wanting(&self) -> Vec<RepoRef> {
        std::mem::take(&mut self.0.borrow_mut().wanting)
            .into_values()
            .collect()
    }

    /// Records that the lock of `repo` failed with `lines`: a later check gives them at each use of the ref, and no
    /// longer asks for it.
    pub fn failed(&self, repo: &RepoRef, lines: Vec<String>) {
        self.0.borrow_mut().failed.insert(repo.key(), lines);
    }

    /// The error lines of `repo` when its lock failed; else `repo` is recorded as wanting.
    fn met(&self, repo: &RepoRef) -> Option<Vec<String>> {
        let mut record = self.0.borrow_mut();
        let key = repo.key();
        if let Some(lines) = record.failed.get(&key) {
            return Some(lines.clone());
        }
        record.wanting.entry(key).or_insert_with(|| repo.clone());
        None
    }
}

/// `<home>/lock.yaml` once read, and the entries that hold a folder a resolution read: it travels from the workflow
/// that points to another one to its target, so the target's document carries every folder read.
#[derive(Default)]
pub(super) struct LockSlot {
    /// `None` before the lock is read, `Some(None)` once its error lines were given.
    lock: Option<Option<Lock>>,
    /// The key and the folder of each entry that holds a folder, in the order first read.
    pub(super) folders: IndexMap<String, PathBuf>,
    /// Where a ref that is not locked, or whose commit the cache lost, is recorded; `None` for a check no lock
    /// follows.
    first_use: Option<FirstUse>,
}

impl LockSlot {
    /// A slot that records the refs to lock in `first_use`, when one is given.
    pub(super) fn new(first_use: Option<&FirstUse>) -> Self {
        Self {
            first_use: first_use.cloned(),
            ..Self::default()
        }
    }
}

/// The lock of `home`, read from disk once into `slot`; its error lines go to `out` the first time, `None` then and
/// after.
fn lock_in<'s>(home: &Path, slot: &'s mut LockSlot, out: &mut Vec<String>) -> Option<&'s Lock> {
    slot.lock
        .get_or_insert_with(|| match read_lock(home) {
            Ok(lock) => Some(lock),
            Err(CliError::Lines { errors, .. }) => {
                out.extend(errors);
                None
            }
            Err(e) => {
                out.push(e.to_string());
                None
            }
        })
        .as_ref()
}

/// The commit the lock of `slot`, once read, records for the repository `key`; `None` when the lock was not read, has
/// no such entry, or holds a folder for it.
pub(super) fn locked_sha(slot: &LockSlot, key: &str) -> Option<String> {
    match &slot.lock.as_ref()?.as_ref()?.get(key)?.pin {
        Pin::Sha(sha) => Some(sha.clone()),
        Pin::Path(_) => None,
    }
}

/// Error lines grouped by the key they belong to.
pub(super) type ByKey = IndexMap<String, Vec<String>>;

/// The error lines of `k`, none when it has none.
pub(super) fn lines_of<'a>(by_key: &'a ByKey, k: &str) -> &'a [String] {
    by_key.get(k).map_or(&[], Vec::as_slice)
}

/// Why the folder of a ref cannot be read.
enum Unread {
    /// The lock does not hold the ref.
    NotLocked,
    /// The ref is locked to the commit `sha`, whose folder `dir` the cache does not hold.
    Missing { sha: String, dir: PathBuf },
    /// The entry holds the folder `dir`, which is not a folder.
    NotFolder(PathBuf),
}

/// The file and the root of a remote file, through the lock (read once into `slot`) and the cache, or the folder an
/// entry holds, read in place and recorded in `slot`: an error line `<prefix>: <message>` for a ref not locked, a
/// commit missing from the cache, a folder that is gone or a file missing from the commit or the folder goes to
/// `out`, and so do the lock file's own lines. Nothing is fetched, and nothing of the project folder, the home or the
/// overlay is read. A slot given a `FirstUse` records there a ref not locked and a commit missing from the cache;
/// for one whose lock failed, the lines are `<prefix>: <each error line of the lock>` instead.
pub(super) fn locate(
    home: &Path,
    slot: &mut LockSlot,
    r: &RemoteRef,
    prefix: &str,
    out: &mut Vec<String>,
) -> Option<(PathBuf, PathBuf)> {
    let key = r.repo.key();
    let pin = lock_in(home, slot, out)?.get(&key).map(|e| e.pin.clone());
    let read = match pin {
        None => Err(Unread::NotLocked),
        Some(Pin::Sha(sha)) => {
            let dir = commit_dir(home, &r.repo, &sha);
            if is_cached(home, &r.repo, &sha) {
                Ok(dir)
            } else {
                Err(Unread::Missing { sha, dir })
            }
        }
        Some(Pin::Path(dir)) if is_dir(&dir) => {
            slot.folders
                .entry(key.clone())
                .or_insert_with(|| dir.clone());
            Ok(dir)
        }
        Some(Pin::Path(dir)) => Err(Unread::NotFolder(dir)),
    };
    let wanting = matches!(read, Err(Unread::NotLocked | Unread::Missing { .. }));
    if wanting && let Some(lines) = slot.first_use.as_ref().and_then(|f| f.met(&r.repo)) {
        out.extend(lines.iter().map(|l| format!("{prefix}: {l}")));
        return None;
    }
    let root = match read {
        Ok(root) => root,
        Err(Unread::NotLocked) => {
            out.push(format!(
                "{prefix}: {key} is not locked; run theway lock {key}"
            ));
            return None;
        }
        Err(Unread::Missing { sha, dir }) => {
            out.push(format!(
                "{prefix}: {key} is locked to {sha} and {} is missing; run theway lock {key}",
                shown(&dir)
            ));
            return None;
        }
        Err(Unread::NotFolder(dir)) => {
            out.push(format!(
                "{prefix}: {key} uses {}, which is not a folder",
                shown(&dir)
            ));
            return None;
        }
    };
    let file = r.segments().fold(root.clone(), |p, s| p.join(s));
    if !is_file(&file) {
        out.push(format!(
            "{prefix}: {} not found in {key} ({})",
            r.path,
            shown(&root)
        ));
        return None;
    }
    Some((file, root))
}

/// The files of remote refs as a check finds them: through `<home>/lock.yaml`, read once, and the cache or the folder
/// an entry holds. Nothing is fetched, and a ref a check would refuse has no file.
pub struct RemoteFiles<'a> {
    home: &'a Path,
    slot: LockSlot,
}

impl<'a> RemoteFiles<'a> {
    pub fn new(home: &'a Path) -> Self {
        Self {
            home,
            slot: LockSlot::default(),
        }
    }

    /// The file `r` names, `None` when the lock, the cache or the folder does not hold it.
    pub fn file(&mut self, r: &RemoteRef) -> Option<PathBuf> {
        locate(self.home, &mut self.slot, r, "", &mut Vec::new()).map(|(file, _)| file)
    }
}

/// The prompt a `uses` value names, read and checked once per file: an error line (`<rel>: <where>: <message>`) for
/// a bad value, a missing file, or a remote ref the lock or the cache does not hold goes to `out`, and so does each
/// error of the prompt file itself, under its `uses`. `None` when the prompt cannot be used.
fn prompt_of(
    ctx: &mut Ctx<'_>,
    v: Option<&Value>,
    place: &str,
    out: &mut Vec<String>,
) -> Option<Rc<Prompt>> {
    let (uses, name, file, root) = if let Some(name) = prompt_ref(v) {
        let uses = prompt_uses(&name);
        let file = if let Some(repo) = &ctx.repo {
            // In a workflow of a repository, a local-form prompt is a file of that repository only.
            let file = repo.join("prompts").join(format!("{name}.md"));
            if !is_file(&file) {
                out.push(format!(
                    "{}: {place}: {uses} not found in {}/prompts",
                    ctx.rel,
                    shown(repo)
                ));
                return None;
            }
            file
        } else {
            let Some(file) = file_of(
                ctx.home,
                ctx.key,
                &StepFileName::Prompt(name.clone()),
                ctx.overlay,
            ) else {
                out.push(format!(
                    "{}: {place}: {uses} not found in {}",
                    ctx.rel,
                    searched(ctx.home, ctx.key, Kind::Prompts)
                ));
                return None;
            };
            file
        };
        (uses, name.to_string(), file, ctx.repo.clone())
    } else if let Some(r) = remote_prompt_ref(v) {
        let prefix = format!("{}: {place}", ctx.rel);
        let (file, root) = locate(ctx.home, &mut ctx.lock, &r, &prefix, out)?;
        let uses = v.and_then(Value::as_str).unwrap_or_default().to_string();
        (uses, r.stem(".md").to_string(), file, Some(root))
    } else {
        out.push(format!("{}: {place}: {}", ctx.rel, rule::USES));
        return None;
    };
    if let Some(known) = ctx.prompts.get(&file) {
        // Two refs of one commit share its file: each step keeps its `uses` as written.
        return known.as_ref().map(|p| {
            if p.uses == uses {
                p.clone()
            } else {
                Rc::new(Prompt {
                    uses,
                    ..Prompt::clone(p)
                })
            }
        });
    }
    // The overlay holds drafts of the project's and the home's files only.
    let overlay = if root.is_some() { None } else { ctx.overlay };
    let text = match read_text_in(&file, overlay) {
        Ok(t) => t,
        Err(e) => {
            out.push(format!("{uses}: cannot be read: {e}"));
            ctx.prompts.insert(file, None);
            return None;
        }
    };
    let parsed = parse_prompt_file(&text);
    let Some(header) = parsed.header else {
        out.push(format!(
            "{uses}: header: missing; a prompt a workflow uses starts with a --- line, YAML holding a description, and a --- line"
        ));
        ctx.prompts.insert(file, None);
        return None;
    };
    for e in &parsed.header_errors {
        out.push(format!("{uses}: {e}"));
    }
    if parsed.body.trim().is_empty() {
        out.push(format!("{uses}: body: must not be empty"));
    }
    for (kind, n) in refs_of(&parsed.body) {
        if kind == "inputs" && !header.inputs.contains_key(&n) {
            out.push(format!(
                "{uses}: body: ${{{{ inputs.{n} }}}} names no input of this prompt"
            ));
        }
    }
    let prompt = Rc::new(Prompt {
        uses,
        name,
        file: file.clone(),
        root,
        header,
        body: parsed.body,
    });
    ctx.prompts.insert(file, Some(prompt.clone()));
    Some(prompt)
}

/// Which matrix references a `with` map may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
enum MatrixKey {
    /// The step's matrix has a mistake: no matrix reference is checked.
    Unchecked,
    /// The step has no matrix.
    Absent,
    Key(String),
}

/// A `with` map at `place`, checked against its prompt: every key declared, every value a string, a number or a
/// boolean, every reference naming something declared, every required input set. Returns each written input's text,
/// `""` for `null`; a required input written `""` or `null` counts as not set, an optional one is the empty string.
fn with_of(
    ctx: &Ctx<'_>,
    v: Option<&Value>,
    place: &str,
    prompt: Option<&Prompt>,
    matrix_key: &MatrixKey,
    on_fail: bool,
    out: &mut Vec<String>,
) -> IndexMap<String, String> {
    let mut set: IndexMap<String, String> = IndexMap::new();
    let mut err = |msg: String| out.push(format!("{}: {place}: {msg}", ctx.rel));
    if let Some(v) = v
        && *v != Value::Null
        && !v.is_map()
    {
        err("must be a map of prompt input name to a value".to_string());
    }
    if let Some(entries) = v.and_then(Value::entries) {
        for (rk, value) in entries {
            let k = key_text(rk);
            if let Some(p) = prompt
                && !p.header.inputs.contains_key(&k)
            {
                err(format!("{} declares no input {}", p.uses, escaped(&k)));
            }
            if matches!(value, Value::Seq(_) | Value::Map(_)) {
                err(format!(
                    "{} must be a string, a number or a boolean",
                    escaped(&k)
                ));
                continue;
            }
            let text = if *value == Value::Null {
                String::new()
            } else {
                scalar_text(value)
            };
            for (kind, name) in refs_of(&text) {
                if kind == "inputs" {
                    if !ctx.inputs.contains_key(&name) {
                        err(format!(
                            "${{{{ inputs.{name} }}}} names no input of the workflow"
                        ));
                    }
                } else if on_fail {
                    err(format!(
                        "${{{{ matrix.{name} }}}} is not allowed in an on-fail"
                    ));
                } else if *matrix_key != MatrixKey::Unchecked
                    && *matrix_key != MatrixKey::Key(name.clone())
                {
                    err(format!(
                        "${{{{ matrix.{name} }}}} names no matrix key of this step"
                    ));
                }
            }
            set.insert(k, text);
        }
    }
    if let Some(p) = prompt {
        for (name, decl) in &p.header.inputs {
            if decl.required && set.get(name).is_none_or(String::is_empty) {
                err(format!("required input {name} is not set"));
            }
        }
    }
    set
}

/// A step's on-fail: its prompt, its model and its inputs as written.
pub(super) struct OnFail {
    pub(super) prompt: Rc<Prompt>,
    pub(super) model: Option<String>,
    pub(super) set: IndexMap<String, String>,
}

/// An on-fail as checked: its prompt when it can be used, its model and its inputs as written.
type CheckedOnFail = (Option<Rc<Prompt>>, Option<String>, IndexMap<String, String>);

/// A step of the workflow, checked, with what its resolution needs.
pub(super) struct Step {
    pub(super) prompt: Rc<Prompt>,
    pub(super) runs_on: RunsOn,
    pub(super) model: Option<String>,
    pub(super) matrix: Option<Matrix>,
    pub(super) written: IndexMap<String, Value>,
    pub(super) set: IndexMap<String, String>,
    pub(super) on_fail: Option<OnFail>,
    pub(super) tries: Option<i64>,
}

/// Checks step `i`; its error lines go to `out` in the order of its keys, then the lines about the whole step.
pub(super) fn check_step(
    ctx: &mut Ctx<'_>,
    raw: &Value,
    i: usize,
    workflow_runs_on: Option<RunsOn>,
    out: &mut Vec<String>,
) -> Option<Step> {
    let at = format!("steps[{i}]");
    let rel = ctx.rel.clone();
    let Some(entries) = raw.entries() else {
        out.push(format!("{rel}: {at}: must be a map that runs a prompt"));
        return None;
    };
    let mut by_key = ByKey::new();
    let mut tail: Vec<String> = Vec::new();
    let has = |k: &str| raw.has(k);

    let prompt = if has("uses") {
        let mut lines = Vec::new();
        let p = prompt_of(ctx, raw.get("uses"), &format!("{at}.uses"), &mut lines);
        by_key.entry("uses".to_string()).or_default().extend(lines);
        p
    } else {
        None
    };
    let mut matrix = None;
    if has("matrix") {
        let v = raw.get("matrix");
        matrix = v.and_then(Value::entries).and_then(matrix_of);
        if matrix.is_none() {
            let message = match v.and_then(Value::entries) {
                Some(e) if e.len() == 1 => {
                    let key = key_text(&e[0].0);
                    if !is_param(&key) {
                        format!("key {} {}", escaped(&key), rule::PARAM)
                    } else {
                        format!("{key} must be a non-empty list of strings")
                    }
                }
                _ => "must be a map with exactly one key".to_string(),
            };
            by_key
                .entry("matrix".to_string())
                .or_default()
                .push(format!("{rel}: {at}.matrix: {message}"));
        }
    }
    // A matrix with a mistake has its one error line: no reference to a matrix key of this step is checked then.
    let matrix_key = match (&matrix, has("matrix")) {
        (None, true) => MatrixKey::Unchecked,
        (None, false) => MatrixKey::Absent,
        (Some(m), _) => MatrixKey::Key(m.key.clone()),
    };
    let mut lines = Vec::new();
    let set = with_of(
        ctx,
        raw.get("with"),
        &format!("{at}.with"),
        prompt.as_deref(),
        &matrix_key,
        false,
        &mut lines,
    );
    by_key.entry("with".to_string()).or_default().extend(lines);
    let written: IndexMap<String, Value> = raw
        .get("with")
        .and_then(Value::entries)
        .unwrap_or_default()
        .iter()
        .map(|(k, v)| (key_text(k), v.clone()))
        .collect();

    let mut on_fail: Option<CheckedOnFail> = None;
    let mut on_fail_model_bad = false;
    if has("on-fail") {
        let v = raw.get("on-fail");
        let mut o = Vec::new();
        if let Some(fail @ Value::Map(fields)) = v {
            for (k, _) in fields {
                let k = key_text(k);
                if !ON_FAIL_KEYS.contains(&k.as_str()) {
                    o.push(format!("{rel}: {at}.on-fail: unknown key {}", escaped(&k)));
                }
            }
            let p = if fail.has("uses") {
                prompt_of(ctx, fail.get("uses"), &format!("{at}.on-fail.uses"), &mut o)
            } else {
                None
            };
            if !fail.has("uses") {
                o.push(format!("{rel}: {at}.on-fail: uses is required"));
            }
            let mut model = None;
            if fail.has("model") {
                match model_of(fail.get("model")) {
                    Some(m) => model = Some(m),
                    None => {
                        on_fail_model_bad = true;
                        o.push(format!("{rel}: {at}.on-fail.model: {}", rule::MODEL));
                    }
                }
            }
            let set = with_of(
                ctx,
                fail.get("with"),
                &format!("{at}.on-fail.with"),
                p.as_deref(),
                &MatrixKey::Absent,
                true,
                &mut o,
            );
            on_fail = Some((p, model, set));
        } else {
            let p = prompt_of(ctx, v, &format!("{at}.on-fail"), &mut o);
            let set = with_of(
                ctx,
                None,
                &format!("{at}.on-fail.with"),
                p.as_deref(),
                &MatrixKey::Absent,
                true,
                &mut o,
            );
            on_fail = Some((p, None, set));
        }
        by_key.entry("on-fail".to_string()).or_default().extend(o);
    }
    let mut tries = None;
    if has("tries") {
        match raw.get("tries") {
            Some(Value::Int(n)) if (1..=10).contains(n) => tries = Some(*n),
            // A whole number written as a float (`2.0`) is that integer.
            Some(Value::Float(n)) if n.fract() == 0.0 && (1.0..=10.0).contains(n) => {
                tries = Some(*n as i64)
            }
            _ => by_key
                .entry("tries".to_string())
                .or_default()
                .push(format!("{rel}: {at}.tries: {}", rule::TRIES)),
        }
    }
    let runs_on = step_runs_on(raw.get("runs-on"), workflow_runs_on);
    if has("runs-on") && runs_on.is_none() {
        by_key
            .entry("runs-on".to_string())
            .or_default()
            .push(format!("{rel}: {at}.runs-on: {}", rule::RUNS_ON));
    }
    let mut model = None;
    let mut model_bad = false;
    if has("model") {
        match model_of(raw.get("model")) {
            Some(m) => model = Some(m),
            None => {
                model_bad = true;
                by_key
                    .entry("model".to_string())
                    .or_default()
                    .push(format!("{rel}: {at}.model: {}", rule::MODEL));
            }
        }
    }
    for (k, _) in entries {
        let k = key_text(k);
        if !STEP_KEYS.contains(&k.as_str()) {
            by_key
                .entry(k.clone())
                .or_default()
                .push(format!("{rel}: {at}.{}: unknown key", escaped(&k)));
        }
    }

    if !has("uses") {
        tail.push(format!("{rel}: {at}: uses is required"));
    }
    if has("on-fail") && !has("tries") {
        tail.push(format!(
            "{rel}: {at}.on-fail: needs tries (an integer from 1 to 10)"
        ));
    }
    if has("tries") && !has("on-fail") {
        tail.push(format!("{rel}: {at}.tries: needs on-fail"));
    }
    if runs_on == Some(RunsOn::Agents) {
        if model.is_none() {
            model = prompt.as_ref().and_then(|p| p.header.model.clone());
        }
        if let Some(p) = &prompt
            && model.is_none()
            && !model_bad
        {
            tail.push(format!(
                "{rel}: {at}.model: the step runs on agents and has no model; set model on the step or in {}",
                p.uses
            ));
        }
        if let Some((p, m, _)) = &mut on_fail {
            if m.is_none() {
                *m = p.as_ref().and_then(|p| p.header.model.clone());
            }
            if let Some(p) = p
                && m.is_none()
                && !on_fail_model_bad
            {
                tail.push(format!(
                    "{rel}: {at}.on-fail.model: the step runs on agents and its on-fail has no model; set model in the on-fail map or in {}",
                    p.uses
                ));
            }
        }
    } else {
        model = None;
        if let Some((_, m, _)) = &mut on_fail {
            *m = None;
        }
    }

    for (k, _) in entries {
        out.extend(lines_of(&by_key, &key_text(k)).iter().cloned());
    }
    // A step with no `with` key still has its required-input lines.
    if !has("with") {
        out.extend(lines_of(&by_key, "with").iter().cloned());
    }
    out.extend(tail);
    let (prompt, runs_on) = (prompt?, runs_on?);
    let on_fail = on_fail.and_then(|(p, model, set)| p.map(|prompt| OnFail { prompt, model, set }));
    Some(Step {
        prompt,
        runs_on,
        model,
        matrix,
        written,
        set,
        on_fail,
        tries,
    })
}
