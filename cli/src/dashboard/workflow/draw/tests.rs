//! `draw_workflow` and `is_default_text`: a workflow's text drawn as cards, and whether it sets the default.

use crate::dashboard::draw::{draw_workflow, is_default_text};
use crate::dashboard::find_prompt::{PromptHead, RemoteHead, RemoteHeads};
use crate::ids::{ProjectKey, PromptName};
use crate::yaml::text::Doc;
use serde_json::{Value as Json, json};

fn prompt(
    name: &str,
    project: Option<&str>,
    description: Option<&str>,
    model: Option<&str>,
) -> PromptHead {
    PromptHead {
        name: PromptName::of(name),
        project: project.map(ProjectKey::of),
        description: description.map(str::to_string),
        model: model.map(str::to_string),
        inputs: Vec::new(),
    }
}

fn prompts() -> Vec<PromptHead> {
    vec![
        prompt("implement", None, Some("Implement it"), Some("opus")),
        prompt("review", None, Some("Review it"), None),
        prompt("review", Some("-p"), Some("Own review"), Some("sonnet")),
        prompt("fix", None, Some("Fix it"), Some("haiku")),
    ]
}

const WORKFLOW: &str = "# The workflow
version: theway.workflow/v1beta1 # a comment
description: Implement and review
runs-on: agents
inputs:
  change:
    description: The change
    required: true
    type: change
  mode:
    description: How
    default: fast
steps:
  # first
  - uses: prompts/implement.md
  - uses: prompts/review.md
    runs-on: session
    matrix:
      lens: [a, b, c]
    on-fail:
      uses: prompts/fix.md
      with:
        why: ${{ inputs.change }}
    tries: 2
  - uses: prompts/review.md
    model: opus
";

fn drawing(text: &str, lines: &[&str], project: Option<&str>) -> Json {
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let project = project.map(ProjectKey::of);
    match draw_workflow(
        &Doc::parse(text),
        &lines,
        &prompts(),
        &RemoteHeads::new(),
        project.as_ref(),
    ) {
        Ok(d) => d,
        Err(reason) => panic!("{reason}"),
    }
}

/// `actual` holds every key of `expected` with its value.
fn matches(actual: &Json, expected: &Json) {
    let e = expected.as_object().expect("an object");
    for (k, v) in e {
        assert_eq!(&actual[k], v, "key {k} of {actual}");
    }
}

#[test]
fn a_workflow_with_comments_is_drawn_inputs_steps_with_their_badges_matrix_and_on_fail() {
    let d = drawing(WORKFLOW, &[], None);
    assert_eq!(d["inputs"], json!(["change", "mode"]));
    assert_eq!(
        d["inputFields"],
        json!([
            { "name": "change", "type": "change", "required": true, "default": null, "description": "The change" },
            { "name": "mode", "type": "text", "required": false, "default": "fast", "description": "How" },
        ])
    );
    assert_eq!(
        json!([d["description"], d["runsOn"], d["default"]]),
        json!(["Implement and review", "agents", false])
    );
    let rows: Vec<Json> = d["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            json!([
                s["name"],
                s["description"],
                s["badge"],
                s["target"],
                s["matrix"],
                s["tries"]
            ])
        })
        .collect();
    assert_eq!(
        Json::Array(rows),
        json!([
            [
                "implement",
                "Implement it",
                "agents · opus",
                "agents",
                null,
                null
            ],
            [
                "review",
                "Review it",
                "session",
                "session",
                "matrix · 3",
                "2"
            ],
            ["review", "Review it", "agents · opus", "agents", null, null],
        ])
    );
    let on_fail = &d["steps"][1]["onFail"];
    matches(
        on_fail,
        &json!({ "name": "fix", "code": false, "description": "Fix it", "badge": "session", "uses": { "prompt": "fix" } }),
    );
    assert_eq!(
        on_fail["with"],
        json!([{ "key": "why", "value": "${{ inputs.change }}" }])
    );
    assert_eq!(
        d["steps"][1]["fields"]["matrix"],
        json!({ "key": "lens", "values": ["a", "b", "c"] })
    );
    // A project's workflow takes its project's own prompt.
    let own = drawing(WORKFLOW, &[], Some("-p"));
    assert_eq!(own["steps"][1]["description"], json!("Own review"));
}

#[test]
fn details_says_where_the_steps_run_as_the_list_does_one_place_mixed_or_none_without_steps() {
    // The client's `stepsRunOn` is left out: the drawings it reads, and each step's target.
    let targets = |text: &str| -> Json {
        let d = drawing(text, &[], None);
        Json::Array(
            d["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["target"].clone())
                .collect(),
        )
    };
    let head = "version: theway.workflow/v1beta1\nruns-on: agents\n";
    // The file's `runs-on` is agents; one step runs in the session.
    assert_eq!(targets(WORKFLOW), json!(["agents", "session", "agents"]));
    assert_eq!(
        targets(&format!(
            "{head}steps:\n  - uses: prompts/implement.md\n  - uses: prompts/review.md\n"
        )),
        json!(["agents", "agents"])
    );
    assert_eq!(
        targets(&format!(
            "{head}steps:\n  - uses: prompts/implement.md\n    runs-on: session\n"
        )),
        json!(["session"])
    );
    assert_eq!(targets(&format!("{head}steps:\n")), json!([]));
    assert_eq!(
        targets(&format!(
            "{head}steps:\n  - uses: prompts/implement.md\n    runs-on: elsewhere\n"
        )),
        json!([null])
    );
}

#[test]
fn lines_go_to_their_card_steps_n_being_0_based_the_workflow_s_own_lines_to_the_inputs_card() {
    let lines = [
        "description: x",
        "steps[0].uses: prompts/x.md not found",
        "steps[1].on-fail.with: required input why is not set",
        "steps[1].tries: must be an integer from 1 to 10",
        "prompts/review.md: model: must be one of opus, sonnet, haiku",
    ];
    let d = drawing(WORKFLOW, &lines, None);
    assert_eq!(d["errors"], json!(["description: x"]));
    let counts: Vec<usize> = d["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["errors"].as_array().unwrap().len())
        .collect();
    assert_eq!(counts, vec![1, 1, 0]);
    assert_eq!(
        d["steps"][1]["onFail"]["errors"],
        json!(["steps[1].on-fail.with: required input why is not set"])
    );
}

#[test]
fn a_workflow_that_does_not_resolve_is_still_drawn_malformed_shapes_included() {
    let text = [
        "version: theway.workflow/v1beta1",
        "inputs: [a]",
        "runs-on: nowhere",
        "steps:",
        "  - 42",
        "  - uses: {x: 1}",
        "    matrix: nope",
        "    with: [a]",
        "    on-fail: 7",
        "  - with: {a: b}",
        "    runs-on: agents",
        "  - uses: prompts/implement.md",
        "    matrix: {a: [x], b: [y]}",
        "    on-fail: {model: opus}",
        "",
    ]
    .join("\n");
    let d = drawing(&text, &[], None);
    let steps = d["steps"].as_array().unwrap();
    let (invalid, odd, missing, two) = (&steps[0], &steps[1], &steps[2], &steps[3]);
    assert_eq!(d["inputs"], json!([]));
    matches(
        invalid,
        &json!({ "valid": false, "name": "Step 1", "badge": null, "target": null, "matrix": null, "onFail": null }),
    );
    matches(
        odd,
        &json!({ "name": "{x: 1}", "code": true, "description": null, "badge": null, "target": null, "matrix": "matrix" }),
    );
    assert_eq!(odd["fields"]["with"], json!({ "source": "[a]" }));
    assert_eq!(odd["fields"]["matrix"], json!({ "source": "nope" }));
    matches(&odd["onFail"], &json!({ "name": "7", "code": true }));
    matches(
        missing,
        &json!({ "name": "No prompt", "code": false, "badge": "agents", "target": "agents" }),
    );
    matches(two, &json!({ "matrix": "matrix", "badge": null }));
    matches(
        &two["onFail"],
        &json!({ "name": "{model: opus}", "code": true }),
    );
    // steps missing or empty: the Inputs card alone.
    let bare = drawing("version: theway.workflow/v1beta1\nsteps: []\n", &[], None);
    assert_eq!(bare["steps"], json!([]));
    // `steps:` with no value parses as a null scalar: the Inputs card alone too.
    for empty in ["steps:\n", "steps: ~\n", "steps: null\n"] {
        let d = drawing(
            &format!("version: theway.workflow/v1beta1\n{empty}"),
            &["steps: must be a non-empty list"],
            None,
        );
        assert_eq!(d["steps"], json!([]));
    }
}

#[test]
fn an_invalid_step_runs_on_gives_no_badge_on_the_step_nor_its_on_fail_a_rejected_matrix_draws_as_its_source()
 {
    let text = [
        "version: theway.workflow/v1beta1",
        "runs-on: agents",
        "steps:",
        "  - uses: prompts/implement.md",
        "    runs-on: bogus",
        "    tries: 2",
        "    on-fail: prompts/review.md",
        "  - uses: prompts/implement.md",
        "    runs-on: [agents]",
        "  - uses: prompts/implement.md",
        "    ? runs-on",
        "  - uses: prompts/implement.md",
        "    matrix: {lens: [1]}",
        "",
    ]
    .join("\n");
    let d = drawing(&text, &[], None);
    let steps = d["steps"].as_array().unwrap();
    let (bogus, list, key_only) = (&steps[0], &steps[1], &steps[2]);
    matches(bogus, &json!({ "badge": null, "target": null }));
    assert_eq!(bogus["fields"]["runsOn"], json!("bogus"));
    matches(
        &bogus["onFail"],
        &json!({ "name": "review", "badge": null }),
    );
    assert_eq!(
        json!([
            [list["badge"], list["target"]],
            [key_only["badge"], key_only["target"]]
        ]),
        json!([[null, null], [null, null]])
    );
    let matrices: Vec<Json> = steps[3..]
        .iter()
        .map(|s| json!([s["matrix"], s["fields"]["matrix"]]))
        .collect();
    assert_eq!(
        Json::Array(matrices),
        json!([["matrix", { "source": "{lens: [1]}" }]])
    );
    // A key that is not a scalar makes the YAML invalid: the text is not drawn.
    let complex =
        format!("{text}  - uses: prompts/implement.md\n    matrix:\n      ? [a]\n      : [x]\n");
    assert_eq!(
        draw_workflow(
            &Doc::parse(&complex),
            &[],
            &prompts(),
            &RemoteHeads::new(),
            None
        ),
        Err("invalid YAML: a key must be a plain value at line 16, column 9".to_string())
    );
}

#[test]
fn an_aliased_runs_on_draws_as_the_resolver_resolves_it_a_matrix_with_too_many_aliases_draws_as_its_source()
 {
    let tens = |s: &str| format!("[{}]", [s; 10].join(", "));
    let text = [
        "version: theway.workflow/v1beta1".to_string(),
        "description: &r agents".to_string(),
        "runs-on: &s session".to_string(),
        "x: &a [1, 1, 1, 1, 1, 1, 1, 1, 1, 1]".to_string(),
        format!("y: &b {}", tens("*a")),
        "steps:".to_string(),
        "  - uses: prompts/implement.md".to_string(),
        "    runs-on: *r".to_string(),
        "  - uses: prompts/implement.md".to_string(),
        "  - uses: prompts/implement.md".to_string(),
        "    matrix:".to_string(),
        format!("      lens: {}", tens("*b")),
        String::new(),
    ]
    .join("\n");
    let d = drawing(&text, &[], None);
    let steps = d["steps"].as_array().unwrap();
    assert_eq!(
        json!([
            [steps[0]["badge"], steps[0]["target"]],
            [steps[1]["badge"], steps[1]["target"]]
        ]),
        json!([["agents · opus", "agents"], ["session", "session"]])
    );
    assert_eq!(steps[2]["matrix"], json!("matrix"));
}

#[test]
fn a_file_is_the_default_from_its_text_whatever_its_steps() {
    assert!(is_default_text(&Doc::parse(
        "version: theway.workflow/v1beta1\ndefault: true\nsteps: 5\n"
    )));
    assert!(!is_default_text(&Doc::parse(
        "version: theway.workflow/v1beta1\ndefault: false\nsteps: []\n"
    )));
    assert!(!is_default_text(&Doc::parse(
        "version: theway.workflow/v1\ndefault: true\n"
    )));
    assert!(!is_default_text(&Doc::parse(
        "version: theway.workflow/v1beta1\ndefault: true\nsteps: [\n"
    )));
    assert!(!is_default_text(&Doc::parse("- a\n")));
}

#[test]
fn a_file_that_cannot_be_drawn_gives_its_first_line_as_the_reason() {
    let reason = |text: &str, lines: &[&str]| {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        draw_workflow(
            &Doc::parse(text),
            &lines,
            &prompts(),
            &RemoteHeads::new(),
            None,
        )
        .err()
    };
    assert_eq!(
        reason("steps: [\n  - a\n", &["invalid YAML: bad"]).as_deref(),
        Some("invalid YAML: bad")
    );
    assert_eq!(
        reason("- a\n", &[]).as_deref(),
        Some("version: must be theway.workflow/v1beta1")
    );
    assert_eq!(
        reason("version: theway.workflow/v1\n", &["version: x"]).as_deref(),
        Some("version: x")
    );
    assert_eq!(
        reason("version: theway.workflow/v1beta1\nsteps: {a: 1}\n", &[]).as_deref(),
        Some("steps: must be a non-empty list")
    );
}

#[test]
fn a_remote_prompt_the_lock_resolves_gives_its_card_its_description_and_model_and_one_it_does_not_gives_none()
 {
    let text = "version: theway.workflow/v1beta1
runs-on: agents
steps:
  - uses: acme/tools/prompts/review.md@v1
    on-fail: acme/tools/prompts/fix.md@v1
    tries: 2
  - uses: acme/tools/prompts/gone.md@v1
    on-fail:
      uses: acme/tools/prompts/review.md@v1
      model: haiku
    tries: 2
";
    let remote = RemoteHeads::from([
        (
            "acme/tools/prompts/review.md@v1".to_string(),
            RemoteHead {
                description: Some("Review it".to_string()),
                model: Some("sonnet".to_string()),
            },
        ),
        (
            "acme/tools/prompts/fix.md@v1".to_string(),
            RemoteHead {
                description: Some("Fix it".to_string()),
                model: None,
            },
        ),
    ]);
    let d = draw_workflow(&Doc::parse(text), &[], &prompts(), &remote, None).expect("drawn");
    let steps = d["steps"].as_array().unwrap();
    let card = |s: &Json| {
        json!([
            s["name"],
            s["code"],
            s["description"],
            s["badge"],
            s["fields"]["uses"]
        ])
    };
    let fail = |s: &Json| {
        json!([
            s["onFail"]["name"],
            s["onFail"]["description"],
            s["onFail"]["badge"],
            s["fields"]["onFail"]
        ])
    };
    assert_eq!(
        json!([
            card(&steps[0]),
            fail(&steps[0]),
            card(&steps[1]),
            fail(&steps[1])
        ]),
        json!([
            ["acme/tools/prompts/review.md@v1", true, "Review it", "agents · sonnet", { "source": "acme/tools/prompts/review.md@v1" }],
            ["acme/tools/prompts/fix.md@v1", "Fix it", "agents", { "source": "acme/tools/prompts/fix.md@v1" }],
            ["acme/tools/prompts/gone.md@v1", true, null, "agents", { "source": "acme/tools/prompts/gone.md@v1" }],
            ["acme/tools/prompts/review.md@v1", "Review it", "agents · haiku", { "source": "acme/tools/prompts/review.md@v1" }],
        ])
    );
}
