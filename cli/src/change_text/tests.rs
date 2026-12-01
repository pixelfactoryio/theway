use crate::change_text::{
    ActiveStatus, Change, ChangeEdit, ChangeTask, change_status, change_text_errors,
    check_change_text, edited_change_text, refusal,
};
use crate::yaml_text::{Value, parse_yaml};

const V: &str = "version: theway.change/v1beta1\n";
const D: &str = "description: Do it\n";
const T: &str = "tasks:\n  - text: a\n";

fn s(parts: &[&str]) -> String {
    parts.concat()
}

#[test]
fn check_change_text_gives_one_issue_per_broken_rule_in_the_file_s_key_order_then_the_missing_keys()
{
    let cases: Vec<(String, Vec<&str>)> = vec![
        ("a: [\n".into(), vec!["invalid YAML"]),
        ("- a\n".into(), vec!["must be a map"]),
        ("".into(), vec!["must be a map"]),
        (
            s(&["version: theway.change/v1\n", D, T]),
            vec!["version: must be theway.change/v1beta1"],
        ),
        (
            s(&["version: theway.change/v1beta\n", D, T]),
            vec!["version: must be theway.change/v1beta1"],
        ),
        (
            s(&[V, "description: \"\"\n", T]),
            vec!["description: must be a non-empty string on one line"],
        ),
        (
            s(&[V, "description: \"a\\nb\"\n", T]),
            vec!["description: must be a non-empty string on one line"],
        ),
        (
            s(&[V, D, "tasks: []\n"]),
            vec!["tasks: must be a list with at least one task"],
        ),
        (
            s(&[V, D, "tasks: a\n"]),
            vec!["tasks: must be a list with at least one task"],
        ),
        (
            s(&[V, D, "tasks:\n  - text: a\n  - b\n"]),
            vec!["tasks[1]: must be a map"],
        ),
        (
            s(&[V, D, "tasks:\n  - text: \"\"\n"]),
            vec!["tasks[0].text: must be a non-empty string"],
        ),
        (
            s(&[V, D, "tasks:\n  - done: true\n"]),
            vec!["tasks[0].text: is required"],
        ),
        (
            s(&[V, D, "tasks:\n  - text: a\n    done: \"yes\"\n"]),
            vec!["tasks[0].done: must be true or false"],
        ),
        (
            s(&[V, D, "tasks:\n  - text: a\n    owner: me\n"]),
            vec!["tasks[0].owner: unknown key"],
        ),
        (s(&[V, D, T, "phase: 1\n"]), vec!["phase: unknown key"]),
        (s(&[D, T]), vec!["version: is required"]),
        (s(&[V, T]), vec!["description: is required"]),
        (s(&[V, D]), vec!["tasks: is required"]),
        (
            s(&["phase: 1\nversion: x\n", T]),
            vec![
                "phase: unknown key",
                "version: must be theway.change/v1beta1",
                "description: is required",
            ],
        ),
    ];
    for (text, issues) in cases {
        let got = check_change_text(&text).err().unwrap_or_default();
        if issues[0].starts_with("invalid YAML") {
            assert_eq!(
                (
                    text.as_str(),
                    got.len(),
                    got[0].starts_with("invalid YAML: ")
                ),
                (text.as_str(), 1, true)
            );
        } else {
            assert_eq!(
                (text.as_str(), got),
                (
                    text.as_str(),
                    issues.iter().map(|i| i.to_string()).collect()
                )
            );
        }
    }
}

#[test]
fn change_text_errors_places_each_issue_on_the_line_of_the_node_its_path_names() {
    let lines = |text: &str| -> Vec<(String, Option<usize>)> {
        change_text_errors(text)
            .into_iter()
            .map(|e| {
                (
                    if e.text.starts_with("invalid YAML") {
                        "invalid YAML".to_string()
                    } else {
                        e.text
                    },
                    e.line,
                )
            })
            .collect()
    };
    let one = |t: &str, l: Option<usize>| vec![(t.to_string(), l)];
    assert_eq!(lines(&s(&[V, D, "tasks:\n  - text: a\n"])), vec![]);
    assert_eq!(
        lines(&s(&[V, D, "tasks: [\n"])),
        one("invalid YAML", Some(4))
    );
    assert_eq!(
        lines(&s(&[V, D, T, "---\na: 1\n"])),
        one("invalid YAML", Some(5))
    );
    assert_eq!(lines("- a\n"), one("must be a map", None));
    assert_eq!(
        lines(&s(&["version: x\n", D, T])),
        one("version: must be theway.change/v1beta1", Some(1))
    );
    assert_eq!(
        lines(&s(&[V, D, "tasks:\n  - text: a\n  - b\n"])),
        one("tasks[1]: must be a map", Some(5))
    );
    assert_eq!(
        lines(&s(&[V, D, "tasks:\n  - text: a\n    owner: me\n"])),
        one("tasks[0].owner: unknown key", Some(5))
    );
    assert_eq!(
        lines(&s(&[V, D, "tasks:\n  - text: a\n  - done: true\n"])),
        one("tasks[1].text: is required", Some(5))
    );
    assert_eq!(
        lines(&s(&[V, D, T, "phase: 1\n"])),
        one("phase: unknown key", Some(5))
    );
    assert_eq!(lines(&s(&[D, T])), one("version: is required", Some(1)));
    assert_eq!(lines(&s(&[V, T])), one("description: is required", Some(1)));
    assert_eq!(
        lines(&s(&[V, D, "tasks:\n  - text: {k: &a v}\n"])),
        one(
            "tasks[0].text: anchors and aliases are not allowed",
            Some(4)
        )
    );
    assert_eq!(
        lines(&s(&["&r\n", V, D, T])),
        one("anchors and aliases are not allowed", None)
    );
}

#[test]
fn change_status_gives_the_api_slug_of_each_status_of_an_active_change() {
    let status = |text: &str| change_status(&check_change_text(text));
    assert_eq!(status("version: x\n"), ActiveStatus::Invalid);
    assert_eq!(
        status(&s(&[V, D, "tasks:\n  - text: a\n  - text: b\n"])),
        ActiveStatus::NotStarted
    );
    assert_eq!(
        status(&s(&[
            V,
            D,
            "tasks:\n  - text: a\n    done: true\n  - text: b\n"
        ])),
        ActiveStatus::InProgress
    );
    assert_eq!(
        status(&s(&[V, D, "tasks:\n  - text: a\n    done: true\n"])),
        ActiveStatus::Ready
    );
    assert_eq!(
        [
            ActiveStatus::Invalid,
            ActiveStatus::InProgress,
            ActiveStatus::NotStarted,
            ActiveStatus::Ready
        ]
        .map(ActiveStatus::as_str),
        ["invalid", "in-progress", "not-started", "ready"]
    );
}

/// A file with comments, quoted and plain scalars and a `>-` description.
const BLOCK: &str = r#"# A change
version: theway.change/v1beta1
description: >-
  Limit requests
  per API key
tasks:
  # the list
  - text: "Add a bucket"   # first
  # above second
  - text: 'Answer 429'
    done: true
  - text: Read the limit
    done: false
  # above fourth
  - text: Document it
# end
"#;

/// The same change in flow style.
const FLOW: &str = r#"# A change
{version: theway.change/v1beta1, description: "Limit requests per API key", tasks: [{text: "Add a bucket"}, {text: 'Answer 429', done: true}, {text: Read the limit, done: false}, {text: Document it}]}
"#;

fn crlf_block() -> String {
    BLOCK.replace('\n', "\r\n")
}

fn task(text: &str, done: bool) -> ChangeTask {
    ChangeTask {
        text: text.to_string(),
        done,
    }
}

fn tasks() -> Vec<ChangeTask> {
    vec![
        task("Add a bucket", false),
        task("Answer 429", true),
        task("Read the limit", false),
        task("Document it", false),
    ]
}

/// The comments of a YAML text, in order: each `#` that starts a line or follows a blank, to its line's end.
fn comments_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            if *c == '#' && (i == 0 || chars[i - 1] == ' ' || chars[i - 1] == '\t') {
                let comment: String = chars[i..].iter().take_while(|c| **c != '\r').collect();
                out.push(comment.trim_end().to_string());
                break;
            }
        }
    }
    out
}

/// The text an edit gives, failing the test on a refusal.
fn edited(text: &str, edit: &ChangeEdit) -> String {
    match edited_change_text(text, edit) {
        Ok(t) => t,
        Err(reason) => panic!("{edit:?}: {reason}"),
    }
}

/// The change a text holds, failing the test when it does not pass the check.
fn change_of(text: &str) -> Change {
    match check_change_text(text) {
        Ok(c) => c,
        Err(issues) => panic!("{}\n{text}", issues.join("; ")),
    }
}

fn moved(list: &[ChangeTask], from: usize, to: usize) -> Vec<ChangeTask> {
    let mut out = list.to_vec();
    let item = out.remove(from);
    out.insert(to, item);
    out
}

struct Case {
    edit: ChangeEdit,
    tasks: Vec<ChangeTask>,
    description: Option<&'static str>,
    removed: Vec<&'static str>,
}

fn with(i: usize, f: impl Fn(&mut ChangeTask)) -> Vec<ChangeTask> {
    let mut out = tasks();
    f(&mut out[i]);
    out
}

/// Each edit, the tasks it gives and the comments it removes from BLOCK.
fn edits() -> Vec<Case> {
    let case = |edit, tasks| Case {
        edit,
        tasks,
        description: None,
        removed: vec![],
    };
    let t = tasks();
    vec![
        case(
            ChangeEdit::Done {
                index: 0,
                done: true,
            },
            with(0, |x| x.done = true),
        ),
        case(
            ChangeEdit::Done {
                index: 1,
                done: false,
            },
            with(1, |x| x.done = false),
        ),
        case(
            ChangeEdit::Done {
                index: 2,
                done: true,
            },
            with(2, |x| x.done = true),
        ),
        case(
            ChangeEdit::Done {
                index: 2,
                done: false,
            },
            tasks(),
        ),
        case(
            ChangeEdit::Text {
                index: 0,
                text: "Add a bucket per key".into(),
            },
            with(0, |x| x.text = "Add a bucket per key".into()),
        ),
        case(
            ChangeEdit::Text {
                index: 1,
                text: "Answer\n429".into(),
            },
            with(1, |x| x.text = "Answer\n429".into()),
        ),
        case(
            ChangeEdit::Text {
                index: 2,
                text: "\n \nRead the limit\n\nand the burst\n  \n".into(),
            },
            with(2, |x| x.text = "Read the limit\n\nand the burst".into()),
        ),
        Case {
            edit: ChangeEdit::Description {
                text: "Limit requests per API key and per IP".into(),
            },
            tasks: tasks(),
            description: Some("Limit requests per API key and per IP"),
            removed: vec![],
        },
        case(
            ChangeEdit::Add {
                index: 4,
                text: "Ship it".into(),
                done: false,
            },
            [t.clone(), vec![task("Ship it", false)]].concat(),
        ),
        case(
            ChangeEdit::Add {
                index: 0,
                text: "Plan\nit".into(),
                done: true,
            },
            [vec![task("Plan\nit", true)], t.clone()].concat(),
        ),
        case(
            ChangeEdit::Add {
                index: 2,
                text: "Middle".into(),
                done: false,
            },
            [
                t[..2].to_vec(),
                vec![task("Middle", false)],
                t[2..].to_vec(),
            ]
            .concat(),
        ),
        case(ChangeEdit::Move { from: 1, to: 3 }, moved(&t, 1, 3)),
        case(ChangeEdit::Move { from: 0, to: 2 }, moved(&t, 0, 2)),
        case(ChangeEdit::Move { from: 3, to: 0 }, moved(&t, 3, 0)),
        Case {
            edit: ChangeEdit::Remove { index: 0 },
            tasks: t[1..].to_vec(),
            description: None,
            removed: vec!["# first"],
        },
        Case {
            edit: ChangeEdit::Remove { index: 1 },
            tasks: t
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 1)
                .map(|(_, x)| x.clone())
                .collect(),
            description: None,
            removed: vec!["# above second"],
        },
        Case {
            edit: ChangeEdit::Remove { index: 3 },
            tasks: t[..3].to_vec(),
            description: None,
            removed: vec!["# above fourth"],
        },
    ]
}

fn expected(c: &Case) -> Change {
    Change {
        description: c
            .description
            .unwrap_or("Limit requests per API key")
            .to_string(),
        tasks: c.tasks.clone(),
    }
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn each_edit_gives_the_expected_change_and_keeps_every_comment_it_does_not_remove_in_block_style() {
    for c in edits() {
        let out = edited(BLOCK, &c.edit);
        assert_eq!((&c.edit, change_of(&out)), (&c.edit, expected(&c)), "{out}");
        let kept: Vec<String> = comments_of(BLOCK)
            .into_iter()
            .filter(|x| !c.removed.contains(&x.as_str()))
            .collect();
        assert_eq!(
            (&c.edit, sorted(comments_of(&out))),
            (&c.edit, sorted(kept)),
            "{out}"
        );
        assert!(!out.contains("done: false\n    done"), "{out}");
        assert!(out.contains("description: >-\n"), "{out}");
    }
}

#[test]
fn each_edit_gives_the_expected_change_on_the_same_file_in_flow_style_which_stays_in_flow_style() {
    for c in edits() {
        let out = edited(FLOW, &c.edit);
        assert_eq!((&c.edit, change_of(&out)), (&c.edit, expected(&c)), "{out}");
        assert_eq!(
            (&c.edit, comments_of(&out)),
            (&c.edit, vec!["# A change".to_string()]),
            "{out}"
        );
        assert!(
            !out.lines().any(|l| l.trim_start().starts_with("- ")),
            "{out}"
        );
        assert!(out.contains("tasks:"), "{out}");
        let body = out.strip_prefix("# A change\n").unwrap_or(&out);
        assert!(body.trim_start().starts_with('{'), "{out}");
    }
    assert!(
        edited(
            FLOW,
            &ChangeEdit::Add {
                index: 4,
                text: "Ship it".into(),
                done: true
            }
        )
        .contains("{text: Ship it, done: true}")
    );
}

#[test]
fn each_edit_of_a_r_n_file_gives_a_text_whose_every_line_break_is_r_n() {
    let source = crlf_block();
    for c in edits() {
        let out = edited(&source, &c.edit);
        let bare = out
            .char_indices()
            .any(|(i, ch)| ch == '\n' && (i == 0 || out.as_bytes()[i - 1] != b'\r'));
        assert_eq!((&c.edit, bare), (&c.edit, false), "{out:?}");
        assert_eq!(
            (&c.edit, change_of(&out)),
            (&c.edit, expected(&c)),
            "{out:?}"
        );
        let kept: Vec<String> = comments_of(&source)
            .into_iter()
            .filter(|x| !c.removed.contains(&x.as_str()))
            .collect();
        assert_eq!(
            (&c.edit, sorted(comments_of(&out))),
            (&c.edit, sorted(kept)),
            "{out:?}"
        );
    }
}

#[test]
fn comments_follow_the_items_one_above_a_task_moves_with_it_one_above_the_first_task_stays_at_the_top_a_trailing_one_moves()
 {
    let lines = |text: String| -> Vec<String> { text.split('\n').map(str::to_string).collect() };
    let index = |l: &[String], s: &str| l.iter().position(|x| x == s).unwrap_or(usize::MAX);
    let after = lines(edited(BLOCK, &ChangeEdit::Move { from: 1, to: 3 }));
    let at = index(&after, "  - text: 'Answer 429'");
    assert_eq!(after[at - 1], "  # above second");
    assert_eq!(after[index(&after, "tasks:") + 1], "  # the list");

    for edit in [
        ChangeEdit::Move { from: 0, to: 2 },
        ChangeEdit::Remove { index: 0 },
    ] {
        let out = lines(edited(BLOCK, &edit));
        assert_eq!(out[index(&out, "tasks:") + 1], "  # the list");
    }
    let first = lines(edited(BLOCK, &ChangeEdit::Move { from: 0, to: 3 }));
    let line = first
        .iter()
        .position(|l| l.contains("Add a bucket"))
        .unwrap_or(usize::MAX);
    assert_eq!(first[line], "  - text: \"Add a bucket\"   # first");
    assert!(line > index(&first, "  - text: Document it"));
}

#[test]
fn unticking_removes_the_done_key_and_no_edit_writes_done_false() {
    let task_map = |text: &str, i: usize| -> Value {
        match parse_yaml(text).expect("parses").get("tasks") {
            Some(Value::Seq(items)) => items[i].clone(),
            _ => panic!("no tasks"),
        }
    };
    let only_text = |t: &str| Value::Map(vec![(Value::Str("text".into()), Value::Str(t.into()))]);
    let out = edited(
        BLOCK,
        &ChangeEdit::Done {
            index: 1,
            done: false,
        },
    );
    assert_eq!(task_map(&out, 1), only_text("Answer 429"));
    assert_eq!(out.matches("done: false").count(), 1);
    let unticked = edited(
        &s(&[V, D, "tasks:\n  - text: a\n    done: false\n  - text: b\n"]),
        &ChangeEdit::Done {
            index: 0,
            done: false,
        },
    );
    assert_eq!(task_map(&unticked, 0), only_text("a"));
    assert!(!unticked.contains("done: false"));
    for c in edits() {
        let out = edited(
            &s(&[
                V,
                D,
                "tasks:\n  - text: a\n  - text: b\n    done: true\n  - text: c\n  - text: e\n  - text: f\n",
            ]),
            &c.edit,
        );
        assert!(!out.contains("done: false"), "{:?}: {out}", c.edit);
    }
}

#[test]
fn a_one_line_text_set_on_a_plain_node_stays_plain_when_that_reads_back_equal_else_is_double_quoted()
 {
    let text = |i: i64, t: &str| ChangeEdit::Text {
        index: i,
        text: t.into(),
    };
    assert!(edited(BLOCK, &text(2, "Read the burst")).contains("\n  - text: Read the burst\n"));
    assert!(
        edited(BLOCK, &text(2, "Read: the burst")).contains("\n  - text: \"Read: the burst\"\n")
    );
    assert!(edited(BLOCK, &text(2, "- a list")).contains("\n  - text: \"- a list\"\n"));
    assert!(
        edited(BLOCK, &text(2, "say \"hi\": now"))
            .contains("\n  - text: \"say \\\"hi\\\": now\"\n")
    );
    assert!(edited(BLOCK, &text(2, "say \"hi\" now")).contains("\n  - text: say \"hi\" now\n"));
    assert!(edited(FLOW, &text(2, "a, b")).contains("{text: \"a, b\", done: false}"));
    assert!(edited(FLOW, &text(3, "a \"b\"")).contains("{text: a \"b\"}"));
    let plain_description = s(&[V, D, "tasks:\n  - text: a\n"]);
    let description = |t: &str| ChangeEdit::Description { text: t.into() };
    assert!(
        edited(&plain_description, &description("a: \"b\""))
            .contains("\ndescription: \"a: \\\"b\\\"\"\n")
    );
    assert!(
        edited(&plain_description, &description("Do it now"))
            .contains("\ndescription: Do it now\n")
    );
    // A quoted node keeps its quotes.
    assert!(edited(BLOCK, &text(1, "Answer 503")).contains("\n  - text: 'Answer 503'\n"));
    assert!(edited(BLOCK, &text(0, "Add one")).contains("\n  - text: \"Add one\"   # first\n"));
}

#[test]
fn a_task_s_text_of_several_lines_reads_back_equal_on_every_style_of_node() {
    let text = "First line\nsecond: line\n\nfourth line";
    for source in [BLOCK.to_string(), FLOW.to_string(), crlf_block()] {
        for index in 0..4 {
            let out = edited(
                &source,
                &ChangeEdit::Text {
                    index,
                    text: text.into(),
                },
            );
            assert_eq!(change_of(&out).tasks[index as usize].text, text, "{out:?}");
        }
        let out = edited(
            &source,
            &ChangeEdit::Add {
                index: 4,
                text: text.into(),
                done: false,
            },
        );
        assert_eq!(change_of(&out).tasks[4].text, text, "{out:?}");
    }
}

#[test]
fn an_edit_that_changes_no_node_returns_the_source_text_and_so_does_one_whose_print_equals_the_source()
 {
    assert_ne!(
        edited(
            BLOCK,
            &ChangeEdit::Done {
                index: 2,
                done: true
            }
        ),
        BLOCK
    );
    for edit in [
        ChangeEdit::Done {
            index: 0,
            done: false,
        },
        ChangeEdit::Move { from: 1, to: 1 },
        ChangeEdit::Done {
            index: 1,
            done: true,
        },
        ChangeEdit::Text {
            index: 3,
            text: "Document it".into(),
        },
        ChangeEdit::Description {
            text: "Limit requests per API key".into(),
        },
    ] {
        assert_eq!((&edit, edited(BLOCK, &edit)), (&edit, BLOCK.to_string()));
    }
    let plain = s(&[V, D, "tasks:\n  - text: a\n    done: true\n  - text: b\n"]);
    assert_eq!(
        edited(&plain, &ChangeEdit::Move { from: 0, to: 1 }),
        s(&[V, D, "tasks:\n  - text: b\n  - text: a\n    done: true\n"])
    );
    assert_eq!(
        edited(
            &edited(&plain, &ChangeEdit::Move { from: 0, to: 1 }),
            &ChangeEdit::Move { from: 1, to: 0 }
        ),
        plain
    );
}

#[test]
fn edited_change_text_refuses_each_case_with_its_reason_and_gives_no_text() {
    let refusals: Vec<(String, ChangeEdit, &str)> = vec![
        (
            BLOCK.into(),
            ChangeEdit::Done {
                index: 4,
                done: true,
            },
            refusal::POSITION,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Text {
                index: -1,
                text: "x".into(),
            },
            refusal::POSITION,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Add {
                index: 5,
                text: "x".into(),
                done: false,
            },
            refusal::POSITION,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Move { from: 0, to: 4 },
            refusal::POSITION,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Remove { index: 4 },
            refusal::POSITION,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Text {
                index: 0,
                text: " \n\t".into(),
            },
            refusal::EMPTY,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Add {
                index: 0,
                text: "".into(),
                done: false,
            },
            refusal::EMPTY,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Description { text: "  ".into() },
            refusal::EMPTY,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Description {
                text: "one\ntwo".into(),
            },
            refusal::ONE_LINE,
        ),
        (
            BLOCK.into(),
            ChangeEdit::Description {
                text: "one\rtwo".into(),
            },
            refusal::ONE_LINE,
        ),
        (
            s(&[V, D, T]),
            ChangeEdit::Remove { index: 0 },
            refusal::LAST_TASK,
        ),
        (
            "version: x\n".into(),
            ChangeEdit::Done {
                index: 0,
                done: true,
            },
            refusal::CHECK,
        ),
        (
            s(&[V, D, "tasks: [\n"]),
            ChangeEdit::Add {
                index: 0,
                text: "x".into(),
                done: false,
            },
            refusal::CHECK,
        ),
        (
            s(&[V, D, "tasks:\n  - &t\n    text: one\n"]),
            ChangeEdit::Done {
                index: 0,
                done: true,
            },
            refusal::CHECK,
        ),
    ];
    for (source, edit, reason) in refusals {
        assert_eq!(
            (&edit, edited_change_text(&source, &edit)),
            (&edit, Err(reason))
        );
    }
    let mut all = vec![
        refusal::POSITION,
        refusal::EMPTY,
        refusal::ONE_LINE,
        refusal::LAST_TASK,
        refusal::CHECK,
    ];
    all.sort();
    let mut want = vec![
        "no task at that position",
        "text is empty",
        "description must be one line",
        "a change keeps at least one task",
        "change.yaml does not pass the check",
    ];
    want.sort();
    assert_eq!(all, want);
}

#[test]
fn a_task_that_starts_with_a_comment_after_its_dash_moves_and_is_removed_whole() {
    let text = "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - # first\n    text: a\n  - text: b\n";
    assert_eq!(
        edited_change_text(text, &ChangeEdit::Move { from: 0, to: 1 }),
        Ok("version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: b\n  - # first\n    text: a\n".to_string())
    );
    assert_eq!(
        edited_change_text(text, &ChangeEdit::Remove { index: 0 }),
        Ok("version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: b\n".to_string())
    );
}
