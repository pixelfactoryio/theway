//! The `theway.workflow/v1beta1` language: a workflow file and the prompts it names, checked and resolved.

use indexmap::IndexMap;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::change::text::non_empty;
use crate::ids::{ChangeId, Kind, ProjectKey, PromptName, StepFileName, WorkflowName};
use crate::io::{Overlay, read_text_in, shown};
use crate::language_schema::{
    InputKind, MODELS, Matrix, ON_FAIL_KEYS, REF, RunsOn, STEP_KEYS, VERSION, WORKFLOW_KEYS,
    is_default_workflow, is_param, matrix_of, prompt_ref, prompt_uses, runs_on_value, step_runs_on,
};
use crate::step_files::{dirs_of, file_of, names_in, searched};
use crate::text::{escaped, split_header};
use crate::yaml::text::{Value, key_text, parse_yaml, scalar_text};

/// The version of the language this one replaces.
const V1: &str = "theway.workflow/v1";

/// Why a workflow file does not resolve.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowError {
    /// A `theway.workflow/v1` file, at its home-relative path.
    V1(String),
    /// Every error line, `<rel>: <where>: <message>`, in file order.
    Lines(Vec<String>),
}

impl WorkflowError {
    /// The error lines.
    pub fn lines(self) -> Vec<String> {
        match self {
            WorkflowError::V1(rel) => {
                vec![format!(
                    "{rel}: {V1} is no longer read: rewrite it as {VERSION}"
                )]
            }
            WorkflowError::Lines(lines) => lines,
        }
    }
}

mod rule {
    pub const NON_EMPTY: &str = "must be a non-empty string";
    pub const BOOL: &str = "must be true or false";
    pub const RUNS_ON: &str = "must be agents or session";
    pub const MODEL: &str = "must be one of opus, sonnet, haiku";
    pub const USES: &str = "must be prompts/<name>.md, <name> lowercase letters and digits in words separated by single hyphens";
    pub const PARAM: &str =
        "must be a param name (lowercase letters, digits and _, starting with a letter)";
    pub const TRIES: &str = "must be an integer from 1 to 10";
    pub const TYPE: &str = "must be text or change";
}

fn model_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) if MODELS.contains(&s.as_str()) => Some(s.clone()),
        _ => None,
    }
}

/// Replaces each reference in `text` in one pass: `f` gives its value, or `None` to keep it as written.
fn substitute(text: &str, f: &dyn Fn(&str, &str) -> Option<String>) -> String {
    REF.replace_all(text, |c: &regex::Captures<'_>| {
        f(&c[1], &c[2]).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// The references of `text`, in order: their kind and name.
fn refs_of(text: &str) -> Vec<(String, String)> {
    REF.captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// A prompt input as its header declares it.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptInput {
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
}

/// The header of a prompt file a workflow uses; its inputs in declaration order.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptHeader {
    pub description: String,
    pub model: Option<String>,
    pub inputs: IndexMap<String, PromptInput>,
}

/// A declaration with its type.
#[derive(Clone, Debug, PartialEq)]
struct Decl {
    input: PromptInput,
    kind: InputKind,
}

/// The input declarations of a map at `at` (`inputs`), checked: each name a param name and each declaration a map
/// with a non-empty `description`, a boolean `required`, a string `default` refused together with `required: true`
/// and, for a workflow, a `type`. Error lines go to `errors` as `<where>: <message>`; a declaration with a valid name
/// is kept.
fn declarations(
    v: &Value,
    at: &str,
    errors: &mut Vec<String>,
    workflow: bool,
) -> IndexMap<String, Decl> {
    let mut out: IndexMap<String, Decl> = IndexMap::new();
    let Some(entries) = v.entries() else {
        errors.push(format!(
            "{at}: must be a map of input name to its declaration"
        ));
        return out;
    };
    let keys: &[&str] = if workflow {
        &["description", "required", "default", "type"]
    } else {
        &["description", "required", "default"]
    };
    for (raw_name, d) in entries {
        let name = key_text(raw_name);
        let place = format!("{at}.{}", escaped(&name));
        if !is_param(&name) {
            errors.push(format!("{place}: {}", rule::PARAM));
            continue;
        }
        let mut decl = Decl {
            input: PromptInput {
                description: String::new(),
                required: false,
                default: None,
            },
            kind: InputKind::Text,
        };
        let Some(fields) = d.entries() else {
            out.insert(name, decl);
            errors.push(format!("{place}: must be a map with a description"));
            continue;
        };
        for (rk, value) in fields {
            let k = key_text(rk);
            if !keys.contains(&k.as_str()) {
                errors.push(format!("{place}: unknown key {}", escaped(&k)));
            } else if k == "description" {
                if non_empty(Some(value)) {
                    decl.input.description = scalar_text(value);
                } else {
                    errors.push(format!("{place}: description {}", rule::NON_EMPTY));
                }
            } else if k == "required" {
                if let Value::Bool(b) = value {
                    decl.input.required = *b;
                } else {
                    errors.push(format!("{place}: required {}", rule::BOOL));
                }
            } else if k == "default" {
                if let Value::Str(s) = value {
                    decl.input.default = Some(s.clone());
                } else {
                    errors.push(format!("{place}: default must be a string"));
                }
            } else if let Some(t) = InputKind::of(value) {
                decl.kind = t;
            } else {
                errors.push(format!("{place}: type {}", rule::TYPE));
            }
        }
        if !d.has("description") {
            errors.push(format!("{place}: description {}", rule::NON_EMPTY));
        }
        if matches!(d.get("required"), Some(Value::Bool(true))) && d.has("default") {
            errors.push(format!(
                "{place}: default is refused together with required: true"
            ));
        }
        if workflow
            && decl.kind == InputKind::Change
            && let Some(def) = &decl.input.default
            && let Err(reason) = ChangeId::parse(def)
        {
            errors.push(format!("{place}: default {reason}"));
        }
        out.insert(name, decl);
    }
    out
}

/// A prompt file split into its header and its body. `header` is `None` when the text does not start with a `---`
/// line followed by a closing `---` line, or when that YAML is not a map holding a `description` key; `body` is then
/// the whole text. `header_errors` holds the header rule errors as `<where>: <message>` lines, empty when `header` is
/// `None`.
pub struct PromptFile {
    pub header: Option<PromptHeader>,
    pub header_errors: Vec<String>,
    pub body: String,
}

/// Splits a prompt file into its header and its body.
pub fn parse_prompt_file(raw: &str) -> PromptFile {
    // A leading BOM is ignored and CRLF line endings read as LF, header and body alike.
    let h = split_header(raw);
    let Some(end) = h.end else {
        return PromptFile {
            header: None,
            header_errors: vec![],
            body: h.text,
        };
    };
    let root = match parse_yaml(&h.lines[1..end].join("\n")) {
        Ok(root) if root.is_map() && root.has("description") => root,
        _ => {
            return PromptFile {
                header: None,
                header_errors: vec![],
                body: h.text,
            };
        }
    };
    let mut header_errors = Vec::new();
    let mut header = PromptHeader {
        description: String::new(),
        model: None,
        inputs: IndexMap::new(),
    };
    for (rk, v) in root.entries().unwrap_or_default() {
        let k = key_text(rk);
        if k == "description" {
            if non_empty(Some(v)) {
                header.description = scalar_text(v);
            } else {
                header_errors.push(format!("description: {}", rule::NON_EMPTY));
            }
        } else if k == "model" {
            match model_of(Some(v)) {
                Some(m) => header.model = Some(m),
                None => header_errors.push(format!("model: {}", rule::MODEL)),
            }
        } else if k == "inputs" {
            for (name, d) in declarations(v, "inputs", &mut header_errors, false) {
                header.inputs.insert(name, d.input);
            }
        } else {
            header_errors.push(format!("{}: unknown key", escaped(&k)));
        }
    }
    // `split_header` made the text LF: the body starts after its leading blank lines.
    let body = h.lines[end + 1..]
        .join("\n")
        .trim_start_matches('\n')
        .to_string();
    PromptFile {
        header: Some(header),
        header_errors,
        body,
    }
}

/// A prompt a workflow names by `uses` or `on-fail`, read and checked.
#[derive(Debug)]
struct Prompt {
    uses: String,
    name: PromptName,
    file: PathBuf,
    header: PromptHeader,
    body: String,
}

/// What a workflow's check needs: where to look, the file's relative path, its inputs, and the prompts read so far.
struct Ctx<'a> {
    home: &'a Path,
    /// The project, or `None` for the global context (the global folders only).
    key: Option<&'a ProjectKey>,
    overlay: Option<&'a Overlay>,
    rel: String,
    inputs: IndexMap<String, Decl>,
    prompts: HashMap<PathBuf, Option<Rc<Prompt>>>,
}

/// Error lines grouped by the key they belong to.
type ByKey = IndexMap<String, Vec<String>>;

/// The error lines of `k`, none when it has none.
fn lines_of<'a>(by_key: &'a ByKey, k: &str) -> &'a [String] {
    by_key.get(k).map_or(&[], Vec::as_slice)
}

/// The prompt a `uses` value names, read and checked once per file: an error line (`<rel>: <where>: <message>`) for
/// a bad value or a missing file goes to `out`, and so does each error of the prompt file itself, under its own
/// `prompts/<name>.md`. `None` when the prompt cannot be used.
fn prompt_of(
    ctx: &mut Ctx<'_>,
    v: Option<&Value>,
    place: &str,
    out: &mut Vec<String>,
) -> Option<Rc<Prompt>> {
    let Some(name) = prompt_ref(v) else {
        out.push(format!("{}: {place}: {}", ctx.rel, rule::USES));
        return None;
    };
    let uses = prompt_uses(&name);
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
    if let Some(known) = ctx.prompts.get(&file) {
        return known.clone();
    }
    let text = match read_text_in(&file, ctx.overlay) {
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
struct OnFail {
    prompt: Rc<Prompt>,
    model: Option<String>,
    set: IndexMap<String, String>,
}

/// An on-fail as checked: its prompt when it can be used, its model and its inputs as written.
type CheckedOnFail = (Option<Rc<Prompt>>, Option<String>, IndexMap<String, String>);

/// A step of the workflow, checked, with what its resolution needs.
struct Step {
    prompt: Rc<Prompt>,
    runs_on: RunsOn,
    model: Option<String>,
    matrix: Option<Matrix>,
    written: IndexMap<String, Value>,
    set: IndexMap<String, String>,
    on_fail: Option<OnFail>,
    tries: Option<i64>,
}

/// Checks step `i`; its error lines go to `out` in the order of its keys, then the lines about the whole step.
fn check_step(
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
        if let Some(Value::Map(fields)) = v {
            for (k, _) in fields {
                let k = key_text(k);
                if !ON_FAIL_KEYS.contains(&k.as_str()) {
                    o.push(format!("{rel}: {at}.on-fail: unknown key {}", escaped(&k)));
                }
            }
            let fail = v.unwrap_or(&Value::Null);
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

/// A prompt's inputs with their final values, and its body substituted with them.
fn run(
    prompt: &Prompt,
    set: &IndexMap<String, String>,
    value: &dyn Fn(&str, &str) -> Option<String>,
) -> (IndexMap<String, String>, String) {
    let w: IndexMap<String, String> = prompt
        .header
        .inputs
        .iter()
        .map(|(name, decl)| {
            let text = match set.get(name) {
                None => decl.default.clone().unwrap_or_default(),
                Some(given) => substitute(given, value),
            };
            (name.clone(), text)
        })
        .collect();
    let body = substitute(&prompt.body, &|kind, name| {
        if kind == "inputs" {
            w.get(name).cloned()
        } else {
            None
        }
    });
    (w, body)
}

/// A workflow input as declared, with its value: set when the document is resolved, else `None`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedInput {
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
    #[serde(rename = "type")]
    pub kind: InputKind,
    pub value: Option<String>,
}

/// One run of a step: its label, every prompt input with its final value, and the prompt's body substituted.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepRun {
    pub label: String,
    pub with: IndexMap<String, String>,
    pub prompt: String,
}

/// The prompt a failed step runs before it runs again.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedOnFail {
    pub uses: String,
    pub file: String,
    pub description: String,
    pub model: Option<String>,
    pub with: IndexMap<String, String>,
    pub label: String,
    pub prompt: String,
}

/// One step of a resolved workflow.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedStep {
    pub index: usize,
    pub uses: String,
    pub file: String,
    pub description: String,
    pub runs_on: RunsOn,
    pub model: Option<String>,
    pub matrix: Option<Matrix>,
    pub with: IndexMap<String, Value>,
    pub runs: Vec<StepRun>,
    pub on_fail: Option<ResolvedOnFail>,
    pub tries: Option<i64>,
}

/// The document `theway workflow <name>` prints for a `theway.workflow/v1beta1` file.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResolvedWorkflow {
    pub name: WorkflowName,
    /// Always `theway.workflow/v1beta1`.
    pub version: &'static str,
    pub description: String,
    pub file: String,
    pub default: bool,
    pub inputs: IndexMap<String, ResolvedInput>,
    pub runs_on: RunsOn,
    pub resolved: bool,
    pub steps: Vec<ResolvedStep>,
}

/// The document without its bulky text, for a session to pass on: no prompt text, no description, no `with` as
/// written.
#[derive(Serialize)]
pub struct CompactWorkflow<'a> {
    name: &'a WorkflowName,
    file: &'a str,
    resolved: bool,
    runs_on: RunsOn,
    inputs: &'a IndexMap<String, ResolvedInput>,
    steps: Vec<CompactStep<'a>>,
}

/// A step of the compact document: its `index`, `uses`, `file`, `runs_on`, `model`, `matrix`, runs, on-fail and
/// `tries`.
#[derive(Serialize)]
struct CompactStep<'a> {
    index: usize,
    uses: &'a str,
    file: &'a str,
    runs_on: RunsOn,
    model: Option<&'a str>,
    matrix: Option<&'a Matrix>,
    runs: Vec<CompactRun<'a>>,
    on_fail: Option<CompactOnFail<'a>>,
    tries: Option<i64>,
}

/// A run of the compact document: its `label` and `with`.
#[derive(Serialize)]
struct CompactRun<'a> {
    label: &'a str,
    with: &'a IndexMap<String, String>,
}

/// An on-fail of the compact document: its `uses`, `file`, `model`, `label` and `with`.
#[derive(Serialize)]
struct CompactOnFail<'a> {
    uses: &'a str,
    file: &'a str,
    model: Option<&'a str>,
    label: &'a str,
    with: &'a IndexMap<String, String>,
}

impl ResolvedWorkflow {
    /// The document without its bulky text (see `CompactWorkflow`).
    pub fn compact(&self) -> CompactWorkflow<'_> {
        CompactWorkflow {
            name: &self.name,
            file: &self.file,
            resolved: self.resolved,
            runs_on: self.runs_on,
            inputs: &self.inputs,
            steps: self
                .steps
                .iter()
                .map(|s| CompactStep {
                    index: s.index,
                    uses: &s.uses,
                    file: &s.file,
                    runs_on: s.runs_on,
                    model: s.model.as_deref(),
                    matrix: s.matrix.as_ref(),
                    runs: s
                        .runs
                        .iter()
                        .map(|r| CompactRun {
                            label: &r.label,
                            with: &r.with,
                        })
                        .collect(),
                    on_fail: s.on_fail.as_ref().map(|o| CompactOnFail {
                        uses: &o.uses,
                        file: &o.file,
                        model: o.model.as_deref(),
                        label: &o.label,
                        with: &o.with,
                    }),
                    tries: s.tries,
                })
                .collect(),
        }
    }
}

/// The workflow `name` of a project, checked and resolved: found in the project folder, then the home (the overlay
/// first), every rule checked and every error collected in file order as `<rel>: <where>: <message>`. `inputs` holds
/// the `--input` values; empty means none given. The `None` key reads the home's global folders only.
pub fn resolve_workflow_file(
    home: &Path,
    key: Option<&ProjectKey>,
    name: &WorkflowName,
    inputs: &IndexMap<String, String>,
    overlay: Option<&Overlay>,
) -> Result<ResolvedWorkflow, WorkflowError> {
    let rel = format!("workflows/{name}.yaml");
    let line = |text: String| WorkflowError::Lines(vec![text]);
    let Some(file) = file_of(home, key, &StepFileName::Workflow(name.clone()), overlay) else {
        return Err(line(format!(
            "{rel}: not found in {}",
            searched(home, key, Kind::Workflows)
        )));
    };
    let text =
        read_text_in(&file, overlay).map_err(|e| line(format!("{rel}: cannot be read: {e}")))?;
    let root = parse_yaml(&text).map_err(|e| line(format!("{rel}: {}", e.reason)))?;
    let version = root.get("version");
    if version.and_then(Value::as_str) == Some(V1) {
        return Err(WorkflowError::V1(rel));
    }
    let Some(entries) = root.entries() else {
        return Err(line(format!("{rel}: version: must be {VERSION}")));
    };
    if version.and_then(Value::as_str) != Some(VERSION) {
        return Err(line(format!("{rel}: version: must be {VERSION}")));
    }

    let mut ctx = Ctx {
        home,
        key,
        overlay,
        rel: rel.clone(),
        inputs: IndexMap::new(),
        prompts: HashMap::new(),
    };
    let mut by_key = ByKey::new();

    let description = root.get("description");
    if root.has("description") && !non_empty(description) {
        by_key
            .entry("description".to_string())
            .or_default()
            .push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if root.has("default") && !matches!(root.get("default"), Some(Value::Bool(_))) {
        by_key
            .entry("default".to_string())
            .or_default()
            .push(format!("{rel}: default: {}", rule::BOOL));
    }
    if let Some(v) = root.get("inputs") {
        let mut decl = Vec::new();
        ctx.inputs = declarations(v, "inputs", &mut decl, true);
        by_key
            .entry("inputs".to_string())
            .or_default()
            .extend(decl.into_iter().map(|l| format!("{rel}: {l}")));
    }
    let mut runs_on = None;
    if let Some(v) = root.get("runs-on") {
        runs_on = runs_on_value(v);
        if runs_on.is_none() {
            by_key
                .entry("runs-on".to_string())
                .or_default()
                .push(format!("{rel}: runs-on: {}", rule::RUNS_ON));
        }
    }
    let mut steps: Vec<Option<Step>> = Vec::new();
    if let Some(list) = root.get("steps") {
        match list {
            Value::Seq(items) if !items.is_empty() => {
                let mut lines = Vec::new();
                for (i, raw) in items.iter().enumerate() {
                    steps.push(check_step(&mut ctx, raw, i, runs_on, &mut lines));
                }
                by_key.entry("steps".to_string()).or_default().extend(lines);
            }
            _ => by_key
                .entry("steps".to_string())
                .or_default()
                .push(format!("{rel}: steps: must be a non-empty list")),
        }
    }
    for (k, _) in entries {
        let k = key_text(k);
        if !WORKFLOW_KEYS.contains(&k.as_str()) {
            by_key
                .entry(k.clone())
                .or_default()
                .push(format!("{rel}: {}: unknown key", escaped(&k)));
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for (k, _) in entries {
        errors.extend(lines_of(&by_key, &key_text(k)).iter().cloned());
    }
    if !root.has("description") {
        errors.push(format!("{rel}: description: {}", rule::NON_EMPTY));
    }
    if !root.has("runs-on") {
        errors.push(format!("{rel}: runs-on: {}", rule::RUNS_ON));
    }
    if !root.has("steps") {
        errors.push(format!("{rel}: steps: must be a non-empty list"));
    }

    // A required input given as `--input <name>=` counts as not given.
    let missing =
        |n: &str, decl: &Decl| decl.input.required && inputs.get(n).is_none_or(String::is_empty);
    for (n, v) in inputs {
        match ctx.inputs.get(n) {
            None => errors.push(format!(
                "--input {}: {rel} declares no such input",
                escaped(n)
            )),
            Some(decl) => {
                if decl.kind == InputKind::Change
                    && !missing(n, decl)
                    && let Err(reason) = ChangeId::parse(v)
                {
                    errors.push(format!("--input {n}: {reason}"));
                }
            }
        }
    }
    if !inputs.is_empty() {
        for (n, decl) in &ctx.inputs {
            if missing(n, decl) {
                errors.push(format!("--input {n}: required input is not given"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(WorkflowError::Lines(errors));
    }

    let resolved = ctx.inputs.iter().all(|(_, d)| !d.input.required) || !inputs.is_empty();
    let mut values: IndexMap<String, String> = IndexMap::new();
    let mut doc_inputs: IndexMap<String, ResolvedInput> = IndexMap::new();
    for (n, d) in &ctx.inputs {
        let value = inputs
            .get(n)
            .cloned()
            .or_else(|| d.input.default.clone())
            .unwrap_or_default();
        if resolved {
            values.insert(n.clone(), value.clone());
        }
        doc_inputs.insert(
            n.clone(),
            ResolvedInput {
                description: d.input.description.clone(),
                required: d.input.required,
                default: d.input.default.clone(),
                kind: d.kind,
                value: resolved.then_some(value),
            },
        );
    }
    let input_value = |n: &str| {
        if resolved {
            values.get(n).cloned()
        } else {
            None
        }
    };

    let doc_steps: Vec<ResolvedStep> = steps
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, s)| {
            let n = i + 1;
            let values: Vec<Option<String>> = match &s.matrix {
                None => vec![None],
                Some(m) => m.values.iter().cloned().map(Some).collect(),
            };
            let runs = values
                .into_iter()
                .map(|mv| {
                    let label = match &mv {
                        None => format!("{n}.{}", s.prompt.name),
                        Some(v) => format!("{n}.{}[{v}]", s.prompt.name),
                    };
                    let (with, prompt) = run(&s.prompt, &s.set, &|kind, name| {
                        if kind == "matrix" {
                            mv.clone()
                        } else {
                            input_value(name)
                        }
                    });
                    StepRun {
                        label,
                        with,
                        prompt,
                    }
                })
                .collect();
            let on_fail = s.on_fail.as_ref().map(|o| {
                let (with, prompt) = run(&o.prompt, &o.set, &|kind, name| {
                    if kind == "inputs" {
                        input_value(name)
                    } else {
                        None
                    }
                });
                ResolvedOnFail {
                    uses: o.prompt.uses.clone(),
                    file: shown(&o.prompt.file),
                    description: o.prompt.header.description.clone(),
                    model: o.model.clone(),
                    with,
                    label: format!("{n}.{}", o.prompt.name),
                    prompt,
                }
            });
            ResolvedStep {
                index: i,
                uses: s.prompt.uses.clone(),
                file: shown(&s.prompt.file),
                description: s.prompt.header.description.clone(),
                runs_on: s.runs_on,
                model: s.model.clone(),
                matrix: s.matrix.clone(),
                with: s.written.clone(),
                runs,
                on_fail,
                tries: s.tries,
            }
        })
        .collect();
    Ok(ResolvedWorkflow {
        name: name.clone(),
        version: VERSION,
        description: description.map(scalar_text).unwrap_or_default(),
        file: shown(&file),
        default: matches!(root.get("default"), Some(Value::Bool(true))),
        inputs: doc_inputs,
        runs_on: runs_on.unwrap_or(RunsOn::Agents),
        resolved,
        steps: doc_steps,
    })
}

/// Whether a file is a project's own or a global one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Project,
    Global,
}

/// The home-relative path of a workflow file of the project `key`'s context: `workflows/<name>.yaml` for a global
/// row (whatever the key, `None` included), or `projects/<key>/workflows/<name>.yaml`.
pub fn marked_path(key: Option<&ProjectKey>, name: &WorkflowName, scope: Scope) -> String {
    match (scope, key) {
        (Scope::Project, Some(k)) => format!("projects/{k}/workflows/{name}.yaml"),
        _ => format!("workflows/{name}.yaml"),
    }
}

/// A named file of a scope.
pub struct Scoped {
    pub name: StepFileName,
    pub scope: Scope,
    pub path: PathBuf,
}

/// The names of `kind` files in the project folder and the home, a project file hiding the global one, sorted; the
/// `None` key lists the home's global folder only, every row with scope `Global`.
fn scoped_names(
    home: &Path,
    key: Option<&ProjectKey>,
    kind: Kind,
    overlay: Option<&Overlay>,
    mut rejected: Option<&mut dyn FnMut(&Path)>,
) -> Vec<Scoped> {
    let dirs = dirs_of(home, key, kind);
    let global_dir = dirs[dirs.len() - 1].clone();
    let own_dir = (dirs.len() > 1).then(|| dirs[0].clone());
    let own = match &own_dir {
        None => Vec::new(),
        Some(d) => names_in(
            d,
            kind,
            rejected.as_mut().map(|r| &mut **r as &mut dyn FnMut(&Path)),
            overlay,
        ),
    };
    let globals = names_in(
        &global_dir,
        kind,
        rejected.as_mut().map(|r| &mut **r as &mut dyn FnMut(&Path)),
        overlay,
    );
    let mut out: Vec<Scoped> = Vec::new();
    if let Some(d) = &own_dir {
        for name in &own {
            out.push(Scoped {
                path: d.join(format!("{name}{}", kind.ext())),
                name: name.clone(),
                scope: Scope::Project,
            });
        }
    }
    for name in globals.into_iter().filter(|n| !own.contains(n)) {
        out.push(Scoped {
            path: global_dir.join(format!("{name}{}", kind.ext())),
            name,
            scope: Scope::Global,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The workflow files `list_workflow_files` lists, without reading them: each one's name, scope and path. A `.yaml`
/// file whose stem is not a valid name is left out.
pub fn workflow_names(
    home: &Path,
    key: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<Scoped> {
    scoped_names(home, key, Kind::Workflows, overlay, None)
}

/// One workflow file of a project, as `list_workflow_files` lists it: `errors` holds every error line of its resolve
/// (empty when it resolves), `error` the first one, `v1` whether it is a `theway.workflow/v1` file, and `doc` the
/// resolved document (`None` when it does not resolve).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowFileItem {
    pub name: WorkflowName,
    pub scope: Scope,
    pub description: Option<String>,
    pub default: bool,
    pub v1: bool,
    pub error: Option<String>,
    pub errors: Vec<String>,
    pub doc: Option<ResolvedWorkflow>,
}

/// One prompt file of a project, as `list_prompt_files` lists it; `error` is its first header rule error.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptFileItem {
    pub name: PromptName,
    pub scope: Scope,
    pub description: Option<String>,
    pub step: bool,
    pub error: Option<String>,
}

/// Every workflow file of a project and of the home, a project file hiding the global one of the same name, sorted
/// by name: its description (`None` when unreadable), its `default` (false for a file of another version), every
/// error line of `resolve_workflow_file` (the first also as `error`) and its resolved document. A `.yaml` file whose
/// stem is not a valid name is warned about and left out. The `None` key lists and checks the home's global files
/// with the global folders only.
pub fn list_workflow_files(
    home: &Path,
    key: Option<&ProjectKey>,
    warn: &mut dyn FnMut(&str, &str),
    overlay: Option<&Overlay>,
) -> Vec<WorkflowFileItem> {
    let mut rejected = |path: &Path| {
        let rel = path.strip_prefix(home).map_or_else(|_| shown(path), shown);
        warn(&rel, "not a valid workflow name");
    };
    let found = scoped_names(home, key, Kind::Workflows, overlay, Some(&mut rejected));
    found
        .into_iter()
        .filter_map(|s| Some((s.name.workflow()?.clone(), s.scope, s.path)))
        .map(|(name, scope, path)| {
            let root = read_text_in(&path, overlay)
                .ok()
                .and_then(|t| parse_yaml(&t).ok());
            let description = root
                .as_ref()
                .filter(|r| r.is_map() && non_empty(r.get("description")))
                .and_then(|r| r.get("description"))
                .map(scalar_text);
            let default = root.as_ref().is_some_and(|r| {
                r.is_map() && is_default_workflow(r.get("version"), r.get("default"))
            });
            let result = resolve_workflow_file(home, key, &name, &IndexMap::new(), overlay);
            let v1 = matches!(result, Err(WorkflowError::V1(_)));
            let (doc, errors) = match result {
                Ok(doc) => (Some(doc), Vec::new()),
                Err(e) => (None, e.lines()),
            };
            WorkflowFileItem {
                name,
                scope,
                description,
                default,
                v1,
                error: errors.first().cloned(),
                errors,
                doc,
            }
        })
        .collect()
}

/// Every `.md` file of the project's and the home's `prompts/` folders, `.default.md` copies left out, a project
/// file hiding the global one, sorted by name: its header's description (else `None`), `step`: whether it has a
/// header that passes the header rules, and `error`: the first header rule error.
pub fn list_prompt_files(
    home: &Path,
    key: Option<&ProjectKey>,
    overlay: Option<&Overlay>,
) -> Vec<PromptFileItem> {
    scoped_names(home, key, Kind::Prompts, overlay, None)
        .into_iter()
        .filter_map(|s| Some((s.name.prompt()?.clone(), s.scope, s.path)))
        .map(|(name, scope, path)| {
            let parsed = read_text_in(&path, overlay)
                .ok()
                .map(|t| parse_prompt_file(&t));
            let (header, errors) = match parsed {
                Some(p) => (p.header, p.header_errors),
                None => (None, Vec::new()),
            };
            let description = header
                .as_ref()
                .filter(|h| !h.description.is_empty())
                .map(|h| h.description.clone());
            PromptFileItem {
                name,
                scope,
                description,
                step: header.is_some() && errors.is_empty(),
                error: errors.first().cloned(),
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;
