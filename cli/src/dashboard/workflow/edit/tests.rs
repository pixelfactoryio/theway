//! The workflow edits, the step and workflow forms, and the anchor check, each output asserted as the edits write it.

use regex::Regex;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::Path;
use std::str::FromStr;

use crate::dashboard::edit::inputs::next_input_name;
use crate::dashboard::edit::{
    NoEdit, add_input, add_step, change_step_prompt, edit_text, move_step, remove_input,
    remove_step, rename_input, rename_matrix_key, set_default, set_input_field, set_matrix,
    set_matrix_values, set_on_fail, set_on_fail_model, set_on_fail_with, set_step_key,
    set_step_with, set_tries, set_workflow_key,
};
use crate::dashboard::find_prompt::{PromptHead, PromptInputRow};
use crate::dashboard::requests::{FieldValue, InputKey};
use crate::dashboard::workflow::form::{step_form, workflow_form};
use crate::ids::PromptName;
use crate::yaml::text::{Doc, parse_yaml};

fn prompt(name: &str, inputs: &[(&str, bool)]) -> PromptHead {
    PromptHead {
        name: PromptName::of(name),
        project: None,
        description: None,
        model: None,
        inputs: inputs
            .iter()
            .map(|(n, required)| PromptInputRow {
                name: n.to_string(),
                required: *required,
                default: None,
                description: format!("{n} input"),
            })
            .collect(),
    }
}

fn implement() -> PromptHead {
    prompt(
        "implement",
        &[("change", true), ("notes", false), ("extra", true)],
    )
}

fn review() -> PromptHead {
    prompt("review", &[("lens", true)])
}

fn plain() -> PromptHead {
    prompt("plain", &[])
}

fn fix() -> PromptHead {
    prompt("fix", &[("why", true), ("how", false)])
}

/// A workflow with comments, blank lines, a `>-` scalar, an unknown key on a step and on the workflow.
const SOURCE: &str = "# The workflow
version: theway.workflow/v1beta1 # the version
description: >-
  Implement and
  review
runs-on: agents
custom: kept # an unknown key
inputs:
  change: # the change
    description: The change
    required: true
    type: change
steps:
  # above the first
  - uses: prompts/implement.md # first trailing
    with:
      change: ${{ inputs.change }}
      notes: \"some notes\" # notes comment

  # above the second
  - uses: prompts/review.md # second trailing
    matrix:
      lens: [a, b]
    on-fail: prompts/fix.md
    tries: 2
    extra: kept
  # above the third
  - uses: 'prompts/plain.md'
    model: opus
";

/// Every comment of a text.
fn comments_of(text: &str) -> Vec<String> {
    let re = Regex::new(r"(?m)(?:^|\s)(#.*)$").unwrap();
    re.captures_iter(text)
        .map(|c| c[1].trim().to_string())
        .collect()
}

/// The parsed value of a text.
fn value(text: &str) -> Json {
    serde_json::to_value(parse_yaml(text).expect("the text parses")).expect("JSON")
}

fn keys(v: &Json) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// Asserts that every comment of `from` is in `to`, except `gone`.
fn keeps_comments(from: &str, to: &str, gone: &[&str]) {
    let after = comments_of(to);
    let lost: Vec<String> = comments_of(from)
        .into_iter()
        .filter(|c| !gone.contains(&c.as_str()) && !after.contains(c))
        .collect();
    assert_eq!(lost, Vec::<String>::new(), "in {to}");
    for g in gone {
        assert!(!after.iter().any(|a| a == g), "{g} still in {to}");
    }
}

fn index_of(text: &str, part: &str) -> i64 {
    text.find(part).map_or(-1, |i| i as i64)
}

#[test]
fn each_shipped_workflow_file_prints_back_identical_when_nothing_is_changed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/home/workflows");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yaml"))
        .collect();
    files.sort();
    assert!(!files.is_empty());
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        assert_eq!(edit_text(&text, |_, _| Ok(None)), text, "{}", f.display());
        assert_eq!(
            yaml_edit::YamlFile::from_str(&text).unwrap().to_string(),
            text
        );
    }
}

#[test]
fn an_edit_that_changes_nothing_gives_the_text_back_one_that_throws_or_does_not_parse_too() {
    assert_eq!(set_step_key(SOURCE, 2, "model", Some("opus")), SOURCE);
    assert_eq!(edit_text(SOURCE, |_, _| Err(NoEdit)), SOURCE);
    assert_eq!(move_step(SOURCE, 0, -1), SOURCE);
    assert_eq!(set_step_key(SOURCE, 9, "model", Some("opus")), SOURCE);
    let broken = "steps: [\n";
    assert_eq!(add_step(broken, 0, &plain()), broken);
}

#[test]
fn a_new_step_is_uses_then_with_the_required_inputs_in_declaration_order_and_is_placed_where_asked()
{
    let out = add_step(SOURCE, 1, &implement());
    let v = value(&out);
    assert_eq!(v["steps"].as_array().unwrap().len(), 4);
    assert_eq!(
        v["steps"][1],
        json!({ "uses": "prompts/implement.md", "with": { "change": "${{ inputs.change }}", "extra": "" } })
    );
    assert_eq!(keys(&v["steps"][1]["with"]), vec!["change", "extra"]);
    keeps_comments(SOURCE, &out, &[]);
    // No `with` for a prompt with no required input; at the end too.
    let end = value(&add_step(SOURCE, 3, &plain()));
    assert_eq!(end["steps"][3], json!({ "uses": "prompts/plain.md" }));
    // The comment above a step moves with it: the new step goes in before it.
    assert!(
        index_of(&out, "# above the second")
            > index_of(
                &out,
                "uses: prompts/implement.md\n    with:\n      change: ${{ inputs.change }}\n      extra"
            )
    );
}

#[test]
fn steps_empty_and_a_file_with_no_steps_take_the_first_step_in_a_block_list() {
    let empty = add_step("version: theway.workflow/v1beta1\nsteps: []\n", 0, &plain());
    assert_eq!(
        empty,
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n"
    );
    let none = add_step("version: theway.workflow/v1beta1\n", 0, &review());
    assert_eq!(
        value(&none),
        json!({
            "version": "theway.workflow/v1beta1",
            "steps": [{ "uses": "prompts/review.md", "with": { "lens": "" } }],
        })
    );
    let nulled = add_step("version: theway.workflow/v1beta1\nsteps:\n", 0, &plain());
    assert_eq!(
        value(&nulled)["steps"],
        json!([{ "uses": "prompts/plain.md" }])
    );
}

#[test]
fn moving_a_step_carries_its_comments_the_comment_above_the_first_step_stays_at_the_top_of_the_list()
 {
    let down = move_step(SOURCE, 0, 1);
    let uses: Vec<Json> = value(&down)["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["uses"].clone())
        .collect();
    assert_eq!(
        uses,
        vec![
            json!("prompts/review.md"),
            json!("prompts/implement.md"),
            json!("prompts/plain.md")
        ]
    );
    keeps_comments(SOURCE, &down, &[]);
    let lines: Vec<&str> = down.split('\n').collect();
    let at = |l: &str| lines.iter().position(|x| *x == l).unwrap();
    // The list's comment stays first; the second step's comment moved up with it; trailing comments moved with
    // their step.
    assert!(at("  # above the first") < at("  # above the second"));
    assert_eq!(
        lines[at("  # above the second") + 1],
        "  - uses: prompts/review.md # second trailing"
    );
    assert!(index_of(&down, "# first trailing") > index_of(&down, "# second trailing"));
    // Unknown keys stay.
    assert_eq!(value(&down)["steps"][0]["extra"], json!("kept"));
    let up = move_step(SOURCE, 2, -1);
    let up_lines: Vec<&str> = up.split('\n').collect();
    let above = up_lines
        .iter()
        .position(|x| *x == "  # above the third")
        .unwrap();
    assert_eq!(up_lines[above + 1], "  - uses: 'prompts/plain.md'");
    assert_eq!(value(&up)["steps"][1]["uses"], json!("prompts/plain.md"));
}

#[test]
fn removing_a_step_removes_its_comments_the_comment_above_the_first_stays_the_last_leaves_steps_empty()
 {
    let out = remove_step(SOURCE, 1);
    assert_eq!(value(&out)["steps"].as_array().unwrap().len(), 2);
    keeps_comments(SOURCE, &out, &["# above the second", "# second trailing"]);
    let first = remove_step(SOURCE, 0);
    keeps_comments(SOURCE, &first, &["# first trailing", "# notes comment"]);
    assert!(first.contains("# above the first"));
    let mut text =
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n".to_string();
    text = remove_step(&text, 0);
    assert_eq!(text, "version: theway.workflow/v1beta1\nsteps: []\n");
    assert_eq!(value(&text)["steps"], json!([]));
}

#[test]
fn changing_a_step_s_prompt_keeps_the_with_keys_it_declares_adds_its_required_inputs_and_removes_the_others()
 {
    let out = change_step_prompt(
        SOURCE,
        0,
        &prompt("other", &[("notes", false), ("lens", true)]),
    );
    let step = &value(&out)["steps"][0];
    assert_eq!(step["uses"], json!("prompts/other.md"));
    assert_eq!(step["with"], json!({ "notes": "some notes", "lens": "" }));
    keeps_comments(SOURCE, &out, &[]);
    // A prompt that declares none of them: with removed.
    let bare = value(&change_step_prompt(SOURCE, 0, &plain()));
    assert_eq!(bare["steps"][0], json!({ "uses": "prompts/plain.md" }));
    // The uses scalar keeps its style.
    assert!(
        change_step_prompt(SOURCE, 2, &review())
            .contains("- uses: 'prompts/review.md'\n    model: opus\n    with:\n      lens: \"\"")
    );
}

#[test]
fn step_keys_runs_on_and_model_set_at_the_end_of_the_step_removed_with_null_unknown_keys_untouched()
{
    let out = set_step_key(SOURCE, 0, "runs-on", Some("session"));
    assert_eq!(
        keys(&value(&out)["steps"][0]),
        vec!["uses", "with", "runs-on"]
    );
    keeps_comments(SOURCE, &out, &[]);
    let removed = set_step_key(SOURCE, 2, "model", None);
    assert_eq!(
        value(&removed)["steps"][2],
        json!({ "uses": "prompts/plain.md" })
    );
    assert_eq!(value(&removed)["custom"], json!("kept"));
}

#[test]
fn with_values_set_in_place_keeping_comments_an_empty_optional_value_removed_the_last_key_removing_with()
 {
    let out = set_step_with(SOURCE, 0, "notes", "other", false);
    assert_eq!(value(&out)["steps"][0]["with"]["notes"], json!("other"));
    assert!(out.contains("# notes comment"));
    let emptied = set_step_with(SOURCE, 0, "notes", "", false);
    assert_eq!(
        value(&emptied)["steps"][0]["with"],
        json!({ "change": "${{ inputs.change }}" })
    );
    let required = set_step_with(SOURCE, 0, "change", "", true);
    assert_eq!(value(&required)["steps"][0]["with"]["change"], json!(""));
    let mut text = set_step_with(SOURCE, 0, "notes", "", false);
    text = set_step_with(&text, 0, "change", "", false);
    assert_eq!(
        value(&text)["steps"][0],
        json!({ "uses": "prompts/implement.md" })
    );
    // A null with is filled with a block map; a with that is not a map is never written.
    let nulled = set_step_with(
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/review.md\n    with:\n",
        0,
        "lens",
        "x",
        true,
    );
    assert_eq!(
        nulled,
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/review.md\n    with:\n      lens: x\n"
    );
    let list =
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/review.md\n    with: [a]\n";
    assert_eq!(set_step_with(list, 0, "lens", "x", true), list);
    // A number value turned into a numeric-looking string reads back as a string.
    let numeric = set_step_with(
        "version: theway.workflow/v1beta1\nsteps:\n  - with:\n      n: 3\n",
        0,
        "n",
        "4",
        true,
    );
    assert_eq!(value(&numeric)["steps"][0]["with"]["n"], json!("4"));
}

#[test]
fn matrix_on_writes_item_null_off_removes_it_values_keep_the_list_s_node_and_style_a_rename_keeps_its_place()
 {
    let off = set_matrix(SOURCE, 1, false);
    assert!(value(&off)["steps"][1].get("matrix").is_none());
    let on = set_matrix(SOURCE, 0, true);
    assert!(on.contains("    matrix:\n      item: null\n"));
    // Flow list: items replaced, flow kept.
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let flow = set_matrix_values(SOURCE, 1, &s(&["x", "y", "z"]));
    assert!(flow.contains("      lens: [x, y, z]\n"));
    // Block list: block kept.
    let block = "version: theway.workflow/v1beta1\nsteps:\n  - matrix:\n      k:\n        - a\n        - b\n";
    assert_eq!(
        set_matrix_values(block, 0, &s(&["c"])),
        "version: theway.workflow/v1beta1\nsteps:\n  - matrix:\n      k:\n        - c\n"
    );
    // A key holding no list gets a flow list; no value writes null.
    let fresh = set_matrix_values(&on, 0, &s(&["p", "q"]));
    assert!(fresh.contains("      item: [p, q]\n"));
    assert!(set_matrix_values(&flow, 1, &[]).contains("      lens: null\n"));
    // Rename in place: the key keeps its place and comments.
    let renamed = rename_matrix_key(block, 0, "lens");
    assert_eq!(
        renamed,
        "version: theway.workflow/v1beta1\nsteps:\n  - matrix:\n      lens:\n        - a\n        - b\n"
    );
    assert_eq!(rename_matrix_key(block, 0, ""), block);
    // A matrix the form cannot show is never written.
    let other = "version: theway.workflow/v1beta1\nsteps:\n  - matrix: {a: [x], b: [y]}\n";
    assert_eq!(set_matrix_values(other, 0, &s(&["z"])), other);
}

#[test]
fn on_fail_a_string_or_a_block_map_of_uses_then_with_a_map_keeps_its_keys_none_removes_on_fail_and_tries()
 {
    // A new on-fail with no required input is a string, and writes tries: 1.
    let plain_out = set_on_fail(SOURCE, 0, Some(&plain()));
    assert_eq!(
        value(&plain_out)["steps"][0]["on-fail"],
        json!("prompts/plain.md")
    );
    assert_eq!(value(&plain_out)["steps"][0]["tries"], json!(1));
    // One with a required input is a block map of uses then with.
    let fixed = set_on_fail(SOURCE, 0, Some(&fix()));
    assert_eq!(
        value(&fixed)["steps"][0]["on-fail"],
        json!({ "uses": "prompts/fix.md", "with": { "why": "" } })
    );
    assert!(fixed.contains(
        "    on-fail:\n      uses: prompts/fix.md\n      with:\n        why: \"\"\n    tries: 1\n"
    ));
    // An existing string replaced by a string keeps tries.
    let replaced = set_on_fail(SOURCE, 1, Some(&plain()));
    assert_eq!(
        value(&replaced)["steps"][1]["on-fail"],
        json!("prompts/plain.md")
    );
    assert_eq!(value(&replaced)["steps"][1]["tries"], json!(2));
    // An existing map keeps its keys and gets its uses; Change rule on its with.
    let map = "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    on-fail:\n      uses: prompts/fix.md\n      model: opus # m\n      with:\n        why: because\n        how: so\n    tries: 3\n";
    let changed = set_on_fail(
        map,
        0,
        Some(&prompt("redo", &[("how", false), ("what", true)])),
    );
    assert_eq!(
        value(&changed)["steps"][0]["on-fail"],
        json!({ "uses": "prompts/redo.md", "model": "opus", "with": { "how": "so", "what": "" } })
    );
    assert!(changed.contains("# m"));
    // None removes on-fail and tries.
    assert_eq!(
        value(&set_on_fail(SOURCE, 1, None))["steps"][1],
        json!({ "uses": "prompts/review.md", "matrix": { "lens": ["a", "b"] }, "extra": "kept" })
    );
}

#[test]
fn a_field_set_under_a_string_on_fail_makes_it_a_block_map_of_uses_followed_only_by_that_key() {
    let withed = set_on_fail_with(SOURCE, 1, "why", "because", true);
    assert_eq!(
        value(&withed)["steps"][1]["on-fail"],
        json!({ "uses": "prompts/fix.md", "with": { "why": "because" } })
    );
    let modeled = set_on_fail_model(SOURCE, 1, Some("haiku"));
    assert_eq!(
        value(&modeled)["steps"][1]["on-fail"],
        json!({ "uses": "prompts/fix.md", "model": "haiku" })
    );
    // An empty optional value under a string writes nothing; null model on a string writes nothing.
    assert_eq!(set_on_fail_with(SOURCE, 1, "how", "", false), SOURCE);
    assert_eq!(set_on_fail_model(SOURCE, 1, None), SOURCE);
    // In a map: the model removed, an emptied on-fail.with removed.
    let mut text = set_on_fail_with(&modeled, 1, "how", "x", false);
    assert_eq!(
        value(&text)["steps"][1]["on-fail"],
        json!({ "uses": "prompts/fix.md", "model": "haiku", "with": { "how": "x" } })
    );
    text = set_on_fail_with(&text, 1, "how", "", false);
    text = set_on_fail_model(&text, 1, None);
    assert_eq!(
        value(&text)["steps"][1]["on-fail"],
        json!({ "uses": "prompts/fix.md" })
    );
}

#[test]
fn tries_an_integer_from_1_to_10_keeps_its_node_null_removes_it() {
    assert_eq!(
        value(&set_tries(SOURCE, 1, Some(5)))["steps"][1]["tries"],
        json!(5)
    );
    assert!(
        value(&set_tries(SOURCE, 1, None))["steps"][1]
            .get("tries")
            .is_none()
    );
    assert_eq!(set_tries(SOURCE, 1, Some(11)), SOURCE);
}

#[test]
fn tries_any_number_shows_as_written_a_value_of_another_kind_cannot_be_shown() {
    let tries_of = |raw: &str| {
        let f = step_form(
            &Doc::parse(&format!("version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    tries: {raw}\n")),
            0,
            &[plain()],
            None,
        )
        .expect("a form");
        assert_eq!(f["valid"], json!(true));
        f["tries"].clone()
    };
    assert_eq!(
        json!([
            tries_of("12"),
            tries_of("0"),
            tries_of("-3"),
            tries_of("2.5"),
            tries_of("2.0")
        ]),
        json!([12, 0, -3, 2.5, 2])
    );
    assert_eq!(
        json!([
            tries_of("\"x\""),
            tries_of("soon"),
            tries_of("[1]"),
            tries_of("{a: 1}"),
            tries_of("true")
        ]),
        json!(["bad", "bad", "bad", "bad", "bad"])
    );
}

#[test]
fn tries_from_1_to_10_replaces_an_out_of_range_one_others_write_nothing() {
    let over = "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    tries: 12 # many\n";
    assert_eq!(
        set_tries(over, 0, Some(3)),
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    tries: 3 # many\n"
    );
    assert_eq!(set_tries(over, 0, Some(11)), over);
    assert_eq!(set_tries(over, 0, Some(0)), over);
}

#[test]
fn workflow_keys_description_always_written_its_folded_style_kept_default_false_removed_runs_on_set()
 {
    let out = set_workflow_key(SOURCE, "description", "Short");
    assert!(out.contains("description: >-\n  Short\n"));
    assert_eq!(
        value(&set_workflow_key(SOURCE, "description", ""))["description"],
        json!("")
    );
    assert_eq!(
        value(&set_workflow_key(SOURCE, "runs-on", "session"))["runs-on"],
        json!("session")
    );
    let on = set_default(SOURCE, true);
    assert_eq!(
        keys(&value(&on)).last().map(String::as_str),
        Some("default")
    );
    let off = set_default(&on, false);
    assert_eq!(value(&off), value(SOURCE));
    keeps_comments(SOURCE, &off, &[]);
    keeps_comments(SOURCE, &on, &[]);
}

#[test]
fn renaming_an_input_rewrites_its_references_in_steps_and_on_fails_with_values_and_no_other_text() {
    let text = "version: theway.workflow/v1beta1
inputs:
  change:
    description: The change
  changes:
    description: Several
steps:
  - uses: prompts/implement.md
    with:
      change: ${{inputs.change}} # tight
      notes: \"see ${{ inputs.change }} and ${{ inputs.changes }}\"
      extra: ${{ matrix.change }}
    matrix:
      change: [a]
  - uses: prompts/review.md
    on-fail:
      uses: prompts/fix.md
      with:
        lens: '${{ inputs.change }}'
";
    let renamed = rename_input(text, "change", "id");
    assert!(renamed.contains("      change: ${{inputs.id}} # tight\n"));
    assert!(renamed.contains("      notes: \"see ${{ inputs.id }} and ${{ inputs.changes }}\"\n"));
    assert!(renamed.contains("      extra: ${{ matrix.change }}\n"));
    assert!(renamed.contains("        lens: '${{ inputs.id }}'\n"));
    assert!(renamed.contains("  changes:\n"));
    // A rename that cannot apply rewrites no reference either.
    assert_eq!(rename_input(text, "change", "changes"), text);
}

#[test]
fn inputs_add_input_input2_rename_in_place_required_removes_default_defaults_remove_keys_last_removed_removes_inputs()
 {
    assert_eq!(next_input_name(&[]), "input");
    assert_eq!(
        next_input_name(&["input".to_string(), "input2".to_string()]),
        "input3"
    );
    let mut text = add_input(SOURCE);
    assert_eq!(
        value(&text)["inputs"]["input"],
        json!({ "description": "" })
    );
    text = add_input(&text);
    assert_eq!(
        keys(&value(&text)["inputs"]),
        vec!["change", "input", "input2"]
    );
    // Rename in place: place, value and comments kept; an empty or taken name writes nothing. yaml-edit keeps the
    // key's trailing comment on its line.
    let renamed = rename_input(SOURCE, "change", "id");
    assert!(renamed.contains("  id: # the change\n    description: The change\n"));
    keeps_comments(SOURCE, &renamed, &[]);
    assert_eq!(rename_input(&text, "input", "change"), text);
    assert_eq!(rename_input(&text, "input", ""), text);
    // A rename rewrites the references to the input, and nothing else.
    assert!(renamed.contains("      change: ${{ inputs.id }}\n"));
    assert!(!renamed.contains("inputs.change"));
    // Fields.
    let text_value = |s: &str| FieldValue::Text(s.to_string());
    let mut t = set_input_field(&text, "input", InputKey::Default, &text_value("x"));
    assert_eq!(
        value(&t)["inputs"]["input"],
        json!({ "description": "", "default": "x" })
    );
    t = set_input_field(&t, "input", InputKey::Required, &FieldValue::Bool(true));
    assert_eq!(
        value(&t)["inputs"]["input"],
        json!({ "description": "", "required": true })
    );
    t = set_input_field(&t, "input", InputKey::Required, &FieldValue::Bool(false));
    t = set_input_field(&t, "input", InputKey::Type, &text_value("change"));
    assert_eq!(
        value(&t)["inputs"]["input"],
        json!({ "description": "", "type": "change" })
    );
    t = set_input_field(&t, "input", InputKey::Type, &text_value("text"));
    t = set_input_field(&t, "input", InputKey::Description, &text_value(""));
    assert_eq!(value(&t)["inputs"]["input"], json!({ "description": "" }));
    // Removing every input removes inputs.
    t = remove_input(
        &remove_input(&remove_input(&t, "input"), "input2"),
        "change",
    );
    assert!(value(&t).get("inputs").is_none());
    // A null inputs or declaration is filled; another value is never written.
    assert_eq!(
        value(&add_input("version: theway.workflow/v1beta1\ninputs:\n"))["inputs"],
        json!({ "input": { "description": "" } })
    );
    assert_eq!(
        value(&set_input_field(
            "inputs:\n  a:\n",
            "a",
            InputKey::Description,
            &text_value("d")
        ))["inputs"],
        json!({ "a": { "description": "d" } })
    );
    let odd = "inputs: [a]\n";
    assert_eq!(add_input(odd), odd);
}

#[test]
fn a_crlf_file_keeps_crlf_on_every_line() {
    let crlf = SOURCE.replace('\n', "\r\n");
    let out = move_step(&crlf, 0, 1);
    assert!(!out.replace("\r\n", "").contains('\n'));
    assert_eq!(
        out.split("\r\n").count(),
        move_step(SOURCE, 0, 1).split('\n').count()
    );
    assert_eq!(edit_text(&crlf, |_, _| Ok(None)), crlf);
}

#[test]
fn anchors_and_aliases_are_detected() {
    assert!(!Doc::has_anchors(SOURCE));
    assert!(Doc::has_anchors("a: &x 1\nb: *x\n"));
    assert!(Doc::has_anchors("a: &x {b: 1}\n"));
}

#[test]
fn the_step_form_reads_each_key_and_marks_what_its_controls_cannot_show() {
    let prompts = [implement(), review(), plain(), fix()];
    let f = step_form(&Doc::parse(SOURCE), 1, &prompts, None).expect("a form");
    assert_eq!(f["valid"], json!(true));
    assert_eq!(f["uses"], json!("prompts/review.md"));
    assert_eq!(f["prompt"], json!({ "name": "review", "project": null }));
    assert_eq!(
        f["matrix"],
        json!({ "state": "edit", "key": "lens", "values": ["a", "b"] })
    );
    assert_eq!(f["onFail"]["value"], json!("fix"));
    assert_eq!(f["onFail"]["model"], json!(null));
    assert_eq!(f["tries"], json!(2));
    let odd = "version: theway.workflow/v1beta1\nsteps:\n  - 42\n  - uses: {a: 1}\n    runs-on: nowhere\n    with:\n      a: {b: c}\n      n: 3\n    matrix: {a: [x], b: [y]}\n    tries: 0\n";
    assert_eq!(
        step_form(&Doc::parse(odd), 0, &prompts, None),
        Some(json!({ "valid": false }))
    );
    let g = step_form(&Doc::parse(odd), 1, &prompts, None).expect("a form");
    assert_eq!(
        json!([g["uses"], g["prompt"], g["runsOn"], g["matrix"], g["tries"]]),
        json!(["{a: 1}", null, "nowhere", { "state": "other" }, 0])
    );
    assert_eq!(
        g["with"],
        json!({ "editable": true, "values": [{ "key": "a", "value": null }, { "key": "n", "value": "3" }] })
    );
    assert_eq!(step_form(&Doc::parse(odd), 5, &prompts, None), None);
    let w = workflow_form(&Doc::parse(
        "description: [x]\ndefault: maybe\ninputs:\n  a:\n  b: 1\n  c:\n    required: yes\n    type: other\n",
    ));
    assert_eq!(
        w,
        Some(json!({
            "description": null,
            "runsOn": null,
            "default": null,
            "inputsEditable": true,
            "inputs": [
                { "name": "a", "editable": true, "type": "text", "description": "", "required": false, "default": "" },
                { "name": "b", "editable": false, "type": "text", "description": null, "required": null, "default": null },
                { "name": "c", "editable": true, "type": "other", "description": "", "required": null, "default": "" },
            ],
        }))
    );
    assert_eq!(
        workflow_form(&Doc::parse("inputs: 5\n")).map(|f| f["inputsEditable"].clone()),
        Some(json!(false))
    );
}

#[test]
fn a_step_that_starts_with_a_comment_after_its_dash_moves_and_is_removed_whole() {
    let text = "version: theway.workflow/v1beta1\nsteps:\n  - # first\n    uses: prompts/a.md\n  - uses: prompts/b.md\n";
    assert_eq!(
        move_step(text, 0, 1),
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/b.md\n  - # first\n    uses: prompts/a.md\n"
    );
    assert_eq!(
        remove_step(text, 0),
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/b.md\n"
    );
    let only = "version: theway.workflow/v1beta1\nsteps: # the steps\n  - # only\n    uses: prompts/a.md\n";
    assert_eq!(
        remove_step(only, 0),
        "version: theway.workflow/v1beta1\nsteps: [] # the steps\n"
    );
}

#[test]
fn a_boolean_or_a_number_set_on_a_key_with_no_value_is_written_after_a_space() {
    assert_eq!(
        set_default("description: x\ndefault:\nsteps: []\n", true),
        "description: x\ndefault: true\nsteps: []\n"
    );
    assert_eq!(
        set_tries(
            "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    tries:\n",
            0,
            Some(3)
        ),
        "version: theway.workflow/v1beta1\nsteps:\n  - uses: prompts/plain.md\n    tries: 3\n"
    );
    let required = set_input_field(
        "inputs:\n  a:\n    required:\nsteps: []\n",
        "a",
        InputKey::Required,
        &FieldValue::Bool(true),
    );
    assert_eq!(required, "inputs:\n  a:\n    required: true\nsteps: []\n");
    assert_eq!(value(&required)["inputs"]["a"], json!({ "required": true }));
}

#[test]
fn renaming_an_input_rewrites_its_references_in_block_scalars_too() {
    let text = "version: theway.workflow/v1beta1
inputs:
  a:
    description: A
steps:
  - uses: prompts/implement.md
    with:
      x: >-
        see ${{ inputs.a }}
      z: |
        line ${{ inputs.a }}
      y: ${{ inputs.a }}
";
    let renamed = rename_input(text, "a", "b");
    assert_eq!(
        renamed,
        text.replace("inputs.a", "inputs.b")
            .replace("  a:\n", "  b:\n")
    );
    let with = &value(&renamed)["steps"][0]["with"];
    assert_eq!(with["x"], json!("see ${{ inputs.b }}"));
    assert_eq!(with["z"], json!("line ${{ inputs.b }}\n"));
    assert_eq!(with["y"], json!("${{ inputs.b }}"));
}

#[test]
fn an_input_field_set_and_an_input_renamed_keep_its_pattern_and_each() {
    let text = "version: theway.workflow/v1beta1
inputs:
  tag:
    description: The tag
    pattern: '^v[0-9]+$'
    each: true
steps:
  - uses: prompts/implement.md
";
    let kept = json!({ "pattern": "^v[0-9]+$", "each": true });
    let both = |t: &str, name: &str| {
        let v = value(t)["inputs"][name].clone();
        json!({ "pattern": v["pattern"], "each": v["each"] })
    };
    let text_value = |s: &str| FieldValue::Text(s.to_string());
    for (key, v) in [
        (InputKey::Description, text_value("Another")),
        (InputKey::Default, text_value("v1")),
        (InputKey::Required, FieldValue::Bool(true)),
        (InputKey::Type, text_value("change")),
    ] {
        let t = set_input_field(text, "tag", key, &v);
        assert_ne!(t, text);
        assert_eq!(both(&t, "tag"), kept);
    }
    let renamed = rename_input(text, "tag", "version");
    assert!(value(&renamed)["inputs"].get("tag").is_none());
    assert_eq!(both(&renamed, "version"), kept);
    assert!(renamed.contains("    pattern: '^v[0-9]+$'\n    each: true\n"));
}
