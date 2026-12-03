//! A prompt file: its header, its declared inputs, and its body.

use indexmap::IndexMap;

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

/// A declaration with its type.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Decl {
    pub(super) input: PromptInput,
    pub(super) kind: InputKind,
}

/// The input declarations of a map at `at` (`inputs`), checked: each name a param name and each declaration a map
/// with a non-empty `description`, a boolean `required`, a string `default` refused together with `required: true`
/// and, for a workflow, a `type`. Error lines go to `errors` as `<where>: <message>`; a declaration with a valid name
/// is kept.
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
