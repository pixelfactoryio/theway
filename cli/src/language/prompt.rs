//! A prompt file: its header, its declared inputs, and its body.

use indexmap::IndexMap;
use regex::Regex;

use crate::change::text::non_empty;
use crate::ids::ChangeId;
use crate::language::rule;
use crate::language::schema::{InputKind, MODELS, is_param};
use crate::text::{escaped, split_header};
use crate::yaml::text::{Value, key_text, parse_yaml, scalar_text};

pub(super) fn model_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) if MODELS.contains(&s.as_str()) => Some(s.clone()),
        _ => None,
    }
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

/// A declaration with its type and, for a workflow input, its `pattern` (compiled, `None` when absent or invalid)
/// and its `each`.
#[derive(Clone, Debug)]
pub(super) struct Decl {
    pub(super) input: PromptInput,
    pub(super) kind: InputKind,
    pub(super) pattern: Option<Regex>,
    pub(super) each: bool,
}

/// The rule of a declared input a value fails.
#[derive(Debug)]
pub(super) enum Failed<'d> {
    /// The change-ID rule, with its reason.
    ChangeId(&'static str),
    /// The input's pattern.
    Pattern(&'d Regex),
}

impl Decl {
    /// The rule `value` fails: the change-ID rule of a `type: change` input first, the pattern only on a value that
    /// passed it; `None` when it passes both.
    pub(super) fn failed(&self, value: &str) -> Option<Failed<'_>> {
        if self.kind == InputKind::Change
            && let Err(reason) = ChangeId::parse(value)
        {
            return Some(Failed::ChangeId(reason));
        }
        self.pattern
            .as_ref()
            .filter(|re| !re.is_match(value))
            .map(Failed::Pattern)
    }
}

/// The input declarations of a map at `at` (`inputs`), checked: each name a param name and each declaration a map
/// with a non-empty `description`, a boolean `required`, a string `default` refused together with `required: true`
/// and, for a workflow, a `type`, a `pattern` the default must match and an `each` set by one input at most, never
/// beside another input of `type: change`. Error lines go to `errors` as `<where>: <message>`, grouped by input in
/// file order; a declaration with a valid name is kept.
pub(super) fn declarations(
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
        &[
            "description",
            "required",
            "default",
            "type",
            "pattern",
            "each",
        ]
    } else {
        &["description", "required", "default"]
    };
    // The error lines of each input, in file order, and the place of each kept input.
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut places: IndexMap<String, (usize, String)> = IndexMap::new();
    for (raw_name, d) in entries {
        let name = key_text(raw_name);
        let place = format!("{at}.{}", escaped(&name));
        groups.push(Vec::new());
        let gi = groups.len() - 1;
        let Some(lines) = groups.last_mut() else {
            continue;
        };
        if !is_param(&name) {
            lines.push(format!("{place}: {}", rule::PARAM));
            continue;
        }
        let mut decl = Decl {
            input: PromptInput {
                description: String::new(),
                required: false,
                default: None,
            },
            kind: InputKind::Text,
            pattern: None,
            each: false,
        };
        places.insert(name.clone(), (gi, place.clone()));
        let Some(fields) = d.entries() else {
            out.insert(name, decl);
            lines.push(format!("{place}: must be a map with a description"));
            continue;
        };
        for (rk, value) in fields {
            let k = key_text(rk);
            if !keys.contains(&k.as_str()) {
                lines.push(format!("{place}: unknown key {}", escaped(&k)));
            } else if k == "description" {
                if non_empty(Some(value)) {
                    decl.input.description = scalar_text(value);
                } else {
                    lines.push(format!("{place}: description {}", rule::NON_EMPTY));
                }
            } else if k == "required" {
                if let Value::Bool(b) = value {
                    decl.input.required = *b;
                } else {
                    lines.push(format!("{place}: required {}", rule::BOOL));
                }
            } else if k == "default" {
                if let Value::Str(s) = value {
                    decl.input.default = Some(s.clone());
                } else {
                    lines.push(format!("{place}: default must be a string"));
                }
            } else if k == "pattern" {
                match value {
                    Value::Str(s) if !s.is_empty() => match Regex::new(s) {
                        Ok(re) => decl.pattern = Some(re),
                        Err(_) => lines.push(format!(
                            "{place}: pattern is not a valid regular expression"
                        )),
                    },
                    _ => lines.push(format!("{place}: pattern {}", rule::NON_EMPTY)),
                }
            } else if k == "each" {
                if let Value::Bool(b) = value {
                    decl.each = *b;
                } else {
                    lines.push(format!("{place}: each {}", rule::BOOL));
                }
            } else if let Some(t) = InputKind::of(value) {
                decl.kind = t;
            } else {
                lines.push(format!("{place}: type {}", rule::TYPE));
            }
        }
        if !d.has("description") {
            lines.push(format!("{place}: description {}", rule::NON_EMPTY));
        }
        if matches!(d.get("required"), Some(Value::Bool(true))) && d.has("default") {
            lines.push(format!(
                "{place}: default is refused together with required: true"
            ));
        }
        if workflow
            && let Some(def) = &decl.input.default
            && let Some(failed) = decl.failed(def)
        {
            lines.push(match failed {
                Failed::ChangeId(reason) => format!("{place}: default {reason}"),
                Failed::Pattern(_) => format!("{place}: default must match pattern"),
            });
        }
        out.insert(name, decl);
    }
    let first_each = out.iter().find(|(_, d)| d.each).map(|(n, _)| n.clone());
    for (n, _) in out.iter().filter(|(_, d)| d.each) {
        let Some((gi, place)) = places.get(n) else {
            continue;
        };
        let Some(lines) = groups.get_mut(*gi) else {
            continue;
        };
        if let Some(first) = &first_each
            && first != n
        {
            lines.push(format!("{place}: each is already set by input {first}"));
        }
        if let Some((other, _)) = out
            .iter()
            .find(|(o, od)| *o != n && od.kind == InputKind::Change)
        {
            lines.push(format!(
                "{place}: each is refused beside the type: change input {other}"
            ));
        }
    }
    errors.extend(groups.into_iter().flatten());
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
