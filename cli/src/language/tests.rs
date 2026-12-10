use indexmap::IndexMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ids::{Kind, ProjectKey, StepFileName, WorkflowName};
use crate::io::shown;
use crate::language::resolve::WorkflowError;
use crate::language::{
    FirstUse, Scope, list_prompt_files, list_workflow_files, resolve_workflow_file,
    resolve_workflow_ref,
};
use crate::step_files::{dirs_of, file_of, searched};

/// The fixture home `test/fixtures/home`.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("test")
        .join("fixtures")
        .join("home")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

/// A home whose `workflows/` and `prompts/` are copies of the fixture ones in `test/fixtures/home/`.
fn fixture_home() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::Builder::new()
        .prefix("theway-core-")
        .tempdir()
        .expect("temp dir");
    let dir = t.path().to_path_buf();
    for folder in ["workflows", "prompts"] {
        for e in fs::read_dir(fixture().join(folder)).expect("readdir") {
            let e = e.expect("entry");
            put(
                &dir.join(folder).join(e.file_name()),
                &fs::read_to_string(e.path()).expect("read"),
            );
        }
    }
    (t, dir)
}

#[test]
fn v1beta1_list_workflow_files_lists_the_four_workflows_and_a_v1_file_with_its_error() {
    let (_t, dir) = fixture_home();
    let mut warned: Vec<String> = Vec::new();
    let before = list_workflow_files(
        &dir,
        Some(&ProjectKey::of("p")),
        &mut |f, t| warned.push(format!("{f}: {t}")),
        None,
    );
    let rows: Vec<_> = before
        .iter()
        .map(|w| {
            (
                w.name.as_str(),
                w.scope,
                w.description.as_deref(),
                w.error.clone(),
                w.errors.clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                "agents",
                Scope::Global,
                Some("Implement, review and open the PR through agents"),
                None,
                vec![]
            ),
            (
                "develop",
                Scope::Global,
                Some(
                    "The tasks done inline in your session, on the working tree, nothing committed"
                ),
                None,
                vec![]
            ),
            (
                "engineering",
                Scope::Global,
                Some("Investigate a request and write its spec and tasks, then review them"),
                None,
                vec![]
            ),
            (
                "engineering-light",
                Scope::Global,
                Some("A short spec and 1 to 3 tasks, reviewed by one grounding critic"),
                None,
                vec![]
            ),
        ]
    );
    assert_eq!(
        before
            .iter()
            .map(|w| w.doc.as_ref().map(|d| d.steps.len()))
            .collect::<Vec<_>>(),
        [6, 1, 3, 3].map(Some)
    );
    put(
        &dir.join("workflows").join("old.yaml"),
        "version: theway.workflow/v1\ndescription: Old\nsteps:\n  - implement:\n",
    );
    let after = list_workflow_files(
        &dir,
        Some(&ProjectKey::of("p")),
        &mut |f, t| warned.push(format!("{f}: {t}")),
        None,
    );
    assert_eq!(
        after
            .iter()
            .filter(|w| w.name.as_str() != "old")
            .cloned()
            .collect::<Vec<_>>(),
        before
    );
    let old = after
        .iter()
        .find(|w| w.name.as_str() == "old")
        .expect("old");
    let line = "workflows/old.yaml: theway.workflow/v1 is no longer read: rewrite it as theway.workflow/v1beta1";
    assert_eq!(
        (
            old.scope,
            old.description.as_deref(),
            old.error.as_deref(),
            old.errors.clone(),
            old.doc.is_none()
        ),
        (
            Scope::Global,
            Some("Old"),
            Some(line),
            vec![line.to_string()],
            true
        )
    );
    assert_eq!(warned, Vec::<String>::new());
}

#[test]
fn v1beta1_list_prompt_files_marks_exactly_the_prompts_the_workflows_use_as_steps() {
    let (_t, dir) = fixture_home();
    let items = list_prompt_files(&dir, Some(&ProjectKey::of("p")), None);
    let mut names: Vec<String> = fs::read_dir(fixture().join("prompts"))
        .expect("readdir")
        .map(|e| {
            e.expect("entry")
                .file_name()
                .to_string_lossy()
                .trim_end_matches(".md")
                .to_string()
        })
        .collect();
    names.sort();
    assert_eq!(
        items.iter().map(|p| p.name.to_string()).collect::<Vec<_>>(),
        names
    );
    let steps = [
        "branch",
        "ci",
        "fix-ci",
        "fix-review",
        "fix-spec",
        "implement",
        "open-pr",
        "review",
        "scaffold",
        "scaffold-light",
        "spec-review",
        "spec-triage",
        "triage",
    ];
    assert_eq!(
        items
            .iter()
            .filter(|p| p.step)
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        steps
    );
    for p in &items {
        assert_eq!(
            (p.name.as_str(), p.scope, p.description.is_none()),
            (
                p.name.as_str(),
                Scope::Global,
                !steps.contains(&p.name.as_str())
            )
        );
    }
}

#[test]
fn v1beta1_the_null_key_reads_the_global_folders_only_a_key_reads_as_before() {
    let (_t, dir) = fixture_home();
    assert_eq!(
        dirs_of(&dir, None, Kind::Workflows),
        vec![dir.join("workflows")]
    );
    assert_eq!(
        dirs_of(&dir, Some(&ProjectKey::of("p")), Kind::Prompts),
        vec![
            dir.join("projects").join("p").join("prompts"),
            dir.join("prompts")
        ]
    );
    assert_eq!(
        searched(&dir, None, Kind::Prompts),
        dir.join("prompts").to_string_lossy()
    );
    let own = dir
        .join("projects")
        .join("p")
        .join("workflows")
        .join("agents.yaml");
    let agents = fs::read_to_string(dir.join("workflows").join("agents.yaml")).expect("read");
    let replaced: String = agents
        .split('\n')
        .map(|l| {
            if l.starts_with("description: ") {
                "description: Own"
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    put(&own, &replaced);
    put(
        &dir.join("projects")
            .join("p")
            .join("prompts")
            .join("own-only.md"),
        "# Own\n",
    );
    assert_eq!(
        file_of(
            &dir,
            None,
            &StepFileName::Workflow(WorkflowName::of("agents")),
            None
        ),
        Some(dir.join("workflows").join("agents.yaml"))
    );
    assert_eq!(
        file_of(
            &dir,
            Some(&ProjectKey::of("p")),
            &StepFileName::Workflow(WorkflowName::of("agents")),
            None
        ),
        Some(own.clone())
    );

    let global = list_workflow_files(&dir, None, &mut |_, _| {}, None);
    assert_eq!(
        global
            .iter()
            .map(|w| (
                w.name.as_str(),
                w.scope,
                w.description.as_deref() == Some("Own")
            ))
            .collect::<Vec<_>>(),
        vec![
            ("agents", Scope::Global, false),
            ("develop", Scope::Global, false),
            ("engineering", Scope::Global, false),
            ("engineering-light", Scope::Global, false),
        ]
    );
    assert_eq!(
        global[0].doc.as_ref().map(|d| d.file.clone()),
        Some(
            dir.join("workflows")
                .join("agents.yaml")
                .to_string_lossy()
                .into_owned()
        )
    );
    let mine = list_workflow_files(&dir, Some(&ProjectKey::of("p")), &mut |_, _| {}, None);
    let agents_row = mine
        .iter()
        .find(|w| w.name.as_str() == "agents")
        .expect("agents");
    assert_eq!(
        (agents_row.scope, agents_row.description.as_deref()),
        (Scope::Project, Some("Own"))
    );
    assert!(
        list_prompt_files(&dir, None, None)
            .iter()
            .all(|p| p.scope == Scope::Global)
    );
    assert!(
        !list_prompt_files(&dir, None, None)
            .iter()
            .any(|p| p.name.as_str() == "own-only")
    );
    assert_eq!(
        list_prompt_files(&dir, Some(&ProjectKey::of("p")), None)
            .iter()
            .find(|p| p.name.as_str() == "own-only")
            .map(|p| p.scope),
        Some(Scope::Project)
    );

    assert_eq!(
        resolve_workflow_file(
            &dir,
            None,
            &WorkflowName::of("nope"),
            &IndexMap::new(),
            None,
            None
        ),
        Err(WorkflowError::Lines(vec![format!(
            "workflows/nope.yaml: not found in {}",
            dir.join("workflows").to_string_lossy()
        )]))
    );
}

#[test]
fn tries_written_as_a_whole_float_resolves_as_that_integer_a_fraction_is_refused() {
    let (_t, dir) = fixture_home();
    let tries_of = |raw: &str| {
        put(
            &dir.join("workflows").join("t.yaml"),
            &format!(
                "version: theway.workflow/v1beta1\ndescription: t\nruns-on: agents\nsteps:\n  - uses: prompts/ci.md\n    on-fail: prompts/fix-ci.md\n    tries: {raw}\n"
            ),
        );
        resolve_workflow_file(
            &dir,
            None,
            &WorkflowName::of("t"),
            &IndexMap::new(),
            None,
            None,
        )
        .map(|w| w.steps[0].tries)
        .map_err(WorkflowError::lines)
    };
    assert_eq!(tries_of("2"), Ok(Some(2)));
    assert_eq!(tries_of("2.0"), Ok(Some(2)));
    assert_eq!(tries_of("10.0"), Ok(Some(10)));
    for bad in ["2.5", "0.0", "11.0", ".nan", ".inf"] {
        assert_eq!(
            tries_of(bad),
            Err(vec![
                "workflows/t.yaml: steps[0].tries: must be an integer from 1 to 10".to_string()
            ]),
            "{bad}"
        );
    }
}

/// An input of the resolved document: its `pattern`, `each` and `value`.
type InputRow = (Option<String>, bool, Option<String>);

/// Writes `workflows/t.yaml` with `inputs` under its `inputs:` key and one `prompts/ci.md` step, and resolves it with
/// the `--input` values `given`: the document's inputs, or the error lines.
fn inputs_of(
    dir: &Path,
    inputs: &str,
    given: &[(&str, &str)],
) -> Result<IndexMap<String, InputRow>, Vec<String>> {
    put(
        &dir.join("workflows").join("t.yaml"),
        &format!(
            "version: theway.workflow/v1beta1\ndescription: t\ninputs:\n{inputs}runs-on: agents\nsteps:\n  - uses: prompts/ci.md\n"
        ),
    );
    let given: IndexMap<String, String> = given
        .iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect();
    resolve_workflow_file(dir, None, &WorkflowName::of("t"), &given, None, None)
        .map(|w| {
            w.inputs
                .into_iter()
                .map(|(n, i)| (n, (i.pattern, i.each, i.value)))
                .collect()
        })
        .map_err(WorkflowError::lines)
}

fn lines(items: &[&str]) -> Vec<String> {
    items
        .iter()
        .map(|l| format!("workflows/t.yaml: {l}"))
        .collect()
}

#[test]
fn a_workflow_input_pattern_checks_its_default_and_each_given_value() {
    let (_t, dir) = fixture_home();
    let x = "  x: {description: x, pattern: '^v[0-9]+$'}\n";
    let pattern = Some("^v[0-9]+$".to_string());
    assert_eq!(
        inputs_of(&dir, x, &[("x", "v12")]),
        Ok(IndexMap::from([(
            "x".to_string(),
            (pattern.clone(), false, Some("v12".to_string()))
        )]))
    );
    assert_eq!(
        inputs_of(&dir, x, &[("x", "12")]),
        Err(vec!["--input x: must match ^v[0-9]+$".to_string()])
    );
    // Searched in the value: an unanchored pattern matches part of it.
    assert_eq!(
        inputs_of(
            &dir,
            "  x: {description: x, pattern: 'v[0-9]'}\n",
            &[("x", "av1b")]
        )
        .map(|i| i["x"].2.clone()),
        Ok(Some("av1b".to_string()))
    );
    // A value given as `x=` is not given: not checked.
    assert_eq!(
        inputs_of(&dir, x, &[("x", "")]).map(|i| i["x"].2.clone()),
        Ok(Some(String::new()))
    );
    // A default is checked; a matching one resolves.
    let with_default =
        |d: &str| format!("  x: {{description: x, default: '{d}', pattern: '^v[0-9]+$'}}\n");
    assert_eq!(
        inputs_of(&dir, &with_default("v1"), &[]).map(|i| i["x"].clone()),
        Ok((pattern.clone(), false, Some("v1".to_string())))
    );
    assert_eq!(
        inputs_of(&dir, &with_default("1"), &[]),
        Err(lines(&["inputs.x: default must match pattern"]))
    );
    // A pattern written with a newline stays on one line.
    assert_eq!(
        inputs_of(
            &dir,
            "  x: {description: x, pattern: \"^a\\nb$\"}\n",
            &[("x", "c")]
        ),
        Err(vec!["--input x: must match ^a\\nb$".to_string()])
    );
    // No pattern: `null`, and `each` is false.
    assert_eq!(
        inputs_of(&dir, "  x: {description: x}\n", &[("x", "a")]),
        Ok(IndexMap::from([(
            "x".to_string(),
            (None, false, Some("a".to_string()))
        )]))
    );
}

#[test]
fn a_pattern_that_is_not_a_non_empty_string_or_does_not_compile_is_refused_and_not_checked() {
    let (_t, dir) = fixture_home();
    for bad in ["''", "1", "[a]", "null", "true"] {
        assert_eq!(
            inputs_of(
                &dir,
                &format!("  x: {{description: x, default: v, pattern: {bad}}}\n"),
                &[]
            ),
            Err(lines(&["inputs.x: pattern must be a non-empty string"])),
            "{bad}"
        );
    }
    assert_eq!(
        inputs_of(
            &dir,
            "  x: {description: x, default: v, pattern: '('}\n",
            &[("x", "z")]
        ),
        Err(lines(&[
            "inputs.x: pattern is not a valid regular expression"
        ]))
    );
}

#[test]
fn default_is_an_unknown_key_of_a_workflow() {
    let (_t, dir) = fixture_home();
    put(
        &dir.join("workflows").join("t.yaml"),
        "version: theway.workflow/v1beta1\ndescription: t\ndefault: true\nruns-on: agents\nsteps:\n  - uses: prompts/ci.md\n",
    );
    assert_eq!(
        resolve_workflow_file(
            &dir,
            None,
            &WorkflowName::of("t"),
            &IndexMap::new(),
            None,
            None
        )
        .map_err(WorkflowError::lines),
        Err(lines(&["default: unknown key"]))
    );
}

#[test]
fn type_is_an_unknown_key_of_a_workflow_input_whatever_its_value() {
    let (_t, dir) = fixture_home();
    for value in ["text", "change"] {
        assert_eq!(
            inputs_of(
                &dir,
                &format!("  c: {{description: c, type: {value}}}\n"),
                &[]
            ),
            Err(lines(&["inputs.c: unknown key type"])),
            "{value}"
        );
    }
}

#[test]
fn the_input_line_of_a_pattern_comes_after_the_unknown_name_line_and_before_the_required_lines() {
    let (_t, dir) = fixture_home();
    let inputs = "  r: {description: r, required: true}\n  x: {description: x, pattern: '^v'}\n";
    assert_eq!(
        inputs_of(&dir, inputs, &[("nope", "1"), ("x", "1")]),
        Err(vec![
            "--input nope: workflows/t.yaml declares no such input".to_string(),
            "--input x: must match ^v".to_string(),
            "--input r: required input is not given".to_string(),
        ])
    );
}

#[test]
fn each_is_a_boolean_set_by_one_input_at_most() {
    let (_t, dir) = fixture_home();
    assert_eq!(
        inputs_of(&dir, "  x: {description: x, each: true}\n", &[("x", "a")]),
        Ok(IndexMap::from([(
            "x".to_string(),
            (None, true, Some("a".to_string()))
        )]))
    );
    assert_eq!(
        inputs_of(&dir, "  x: {description: x, each: false}\n", &[("x", "a")]).map(|i| i["x"].1),
        Ok(false)
    );
    for bad in ["yes", "1", "'true'"] {
        assert_eq!(
            inputs_of(
                &dir,
                &format!("  x: {{description: x, each: {bad}}}\n"),
                &[]
            ),
            Err(lines(&["inputs.x: each must be true or false"])),
            "{bad}"
        );
    }
    assert_eq!(
        inputs_of(
            &dir,
            "  a: {description: a, each: true}\n  b: {description: b, each: false}\n  c: {description: c, each: true}\n  d: {description: d, each: true}\n",
            &[]
        ),
        Err(lines(&[
            "inputs.c: each is already set by input a",
            "inputs.d: each is already set by input a",
        ]))
    );
    // An `each: true` input beside other inputs gets no line of its own.
    assert_eq!(
        inputs_of(
            &dir,
            "  x: {description: x, each: true, default: v}\n  c: {description: c}\n  d: {description: d, pattern: '^a'}\n",
            &[]
        )
        .map(|i| i.values().map(|r| r.1).collect::<Vec<_>>()),
        Ok(vec![true, false, false])
    );
    // An error line stays with its input, in file order.
    assert_eq!(
        inputs_of(
            &dir,
            "  c: {description: c}\n  x: {description: x, each: true, pattern: ''}\n  y: {description: y, each: 1}\n",
            &[]
        ),
        Err(lines(&[
            "inputs.x: pattern must be a non-empty string",
            "inputs.y: each must be true or false",
        ]))
    );
}

#[test]
fn pattern_and_each_on_a_prompt_header_input_stay_unknown_keys() {
    let file = crate::language::parse_prompt_file(
        "---\ndescription: p\ninputs:\n  x:\n    description: x\n    pattern: '^a'\n    each: true\n---\nbody\n",
    );
    assert_eq!(
        file.header_errors,
        vec![
            "inputs.x: unknown key pattern".to_string(),
            "inputs.x: unknown key each".to_string(),
        ]
    );
}

#[test]
fn the_shipped_workflows_resolve_with_no_pattern_and_each_false_on_every_input() {
    let (_t, dir) = fixture_home();
    for name in ["agents", "develop", "engineering", "engineering-light"] {
        let w = resolve_workflow_file(
            &dir,
            None,
            &WorkflowName::of(name),
            &IndexMap::new(),
            None,
            None,
        )
        .unwrap_or_else(|e| panic!("{name}: {:?}", e.lines()));
        assert!(!w.inputs.is_empty(), "{name}");
        assert_eq!((name, w.uses), (name, None));
        for (n, i) in &w.inputs {
            assert_eq!(
                (name, n.as_str(), &i.pattern, i.each),
                (name, n.as_str(), &None, false)
            );
        }
    }
}

// ---- A prompt of another repository by ref ----

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const TAG: &str = "---\ndescription: Tag the release\nmodel: sonnet\ninputs:\n  version:\n    description: v\n    required: true\n---\n\nTag ${{ inputs.version }}, see notes/tag.md.\n";
const FIX_TAG: &str = "---\ndescription: Fix the tag\nmodel: opus\n---\n\nFix the tag.\n";

/// A fixture home with `acme/tools@v1` locked to `SHA` and its commit in the cache, holding `prompts/tag.md` and
/// `prompts/fix-tag.md`; returns the commit's folder too.
fn remote_home() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (t, dir) = fixture_home();
    put(
        &dir.join("lock.yaml"),
        &format!("version: theway.lock/v1beta1\nrepositories:\n  acme/tools@v1:\n    sha: {SHA}\n"),
    );
    let root = dir.join("cache").join("acme").join("tools").join(SHA);
    put(&root.join("prompts").join("tag.md"), TAG);
    put(&root.join("prompts").join("fix-tag.md"), FIX_TAG);
    (t, dir, root)
}

/// Writes `workflows/t.yaml` with `steps` under its `steps:` key and resolves it for the project `p`.
fn steps_of(
    dir: &Path,
    steps: &str,
) -> Result<crate::language::document::ResolvedWorkflow, Vec<String>> {
    put(
        &dir.join("workflows").join("t.yaml"),
        &format!(
            "version: theway.workflow/v1beta1\ndescription: t\nruns-on: agents\nsteps:\n{steps}"
        ),
    );
    resolve_workflow_file(
        dir,
        Some(&ProjectKey::of("p")),
        &WorkflowName::of("t"),
        &IndexMap::new(),
        None,
        None,
    )
    .map_err(WorkflowError::lines)
}

const REMOTE_STEP: &str = "  - uses: acme/tools/prompts/tag.md@v1\n    with:\n      version: v2\n";

#[test]
fn a_locked_remote_step_resolves_from_the_cache_with_its_root_and_its_file_name_as_label() {
    let (_t, dir, root) = remote_home();
    let doc = steps_of(&dir, &format!("  - uses: prompts/ci.md\n{REMOTE_STEP}")).expect("resolves");
    let s = &doc.steps[1];
    assert_eq!(
        (
            s.uses.as_str(),
            s.file.clone(),
            s.root.clone(),
            s.model.as_deref()
        ),
        (
            "acme/tools/prompts/tag.md@v1",
            shown(&root.join("prompts").join("tag.md")),
            Some(shown(&root)),
            Some("sonnet")
        )
    );
    assert_eq!(s.description, "Tag the release");
    assert_eq!(s.runs[0].label, "2.tag");
    assert_eq!(s.runs[0].prompt, "Tag v2, see notes/tag.md.\n");
    assert_eq!(doc.steps[0].root, None);
}

/// `steps_of` with a `FirstUse`.
fn steps_met(
    dir: &Path,
    steps: &str,
    first_use: &FirstUse,
) -> Result<crate::language::document::ResolvedWorkflow, Vec<String>> {
    put(
        &dir.join("workflows").join("t.yaml"),
        &format!(
            "version: theway.workflow/v1beta1\ndescription: t\nruns-on: agents\nsteps:\n{steps}"
        ),
    );
    resolve_workflow_file(
        dir,
        Some(&ProjectKey::of("p")),
        &WorkflowName::of("t"),
        &IndexMap::new(),
        None,
        Some(first_use),
    )
    .map_err(WorkflowError::lines)
}

#[test]
fn a_first_use_collects_each_ref_to_lock_once_and_the_check_writes_nothing() {
    let (_t, dir, root) = remote_home();
    let lock = fs::read_to_string(dir.join("lock.yaml")).expect("lock");
    let first_use = FirstUse::default();
    let keys = |f: &FirstUse| -> Vec<String> { f.take_wanting().iter().map(|r| r.key()).collect() };

    // A ref the lock and the cache hold is not collected.
    let doc = steps_met(&dir, REMOTE_STEP, &first_use).expect("resolves");
    assert_eq!(doc.steps[0].root, Some(shown(&root)));
    assert_eq!(keys(&first_use), Vec::<String>::new());

    // A ref with no entry, used twice, and a locked commit the cache lost: each once, in the order read, with the
    // lines of a check no lock follows.
    fs::remove_dir_all(&root).expect("remove");
    let other = "  - uses: acme/other/prompts/tag.md@v1\n";
    let lines =
        steps_met(&dir, &format!("{other}{other}{REMOTE_STEP}"), &first_use).expect_err("refused");
    assert_eq!(
        lines,
        [
            "workflows/t.yaml: steps[0].uses: acme/other@v1 is not locked; run theway lock acme/other@v1".to_string(),
            "workflows/t.yaml: steps[1].uses: acme/other@v1 is not locked; run theway lock acme/other@v1".to_string(),
            format!(
                "workflows/t.yaml: steps[2].uses: acme/tools@v1 is locked to {SHA} and {} is missing; run theway lock acme/tools@v1",
                shown(&root)
            ),
        ]
    );
    assert_eq!(keys(&first_use), ["acme/other@v1", "acme/tools@v1"]);
    assert_eq!(keys(&first_use), Vec::<String>::new());

    // A ref whose lock failed gives the lock's lines at each use and is not collected again.
    let repo = crate::lock::refs::RepoRef::parse("acme/other@v1").expect("ref");
    first_use.failed(
        &repo,
        vec!["acme/other@v1: cannot read https://github.com/acme/other".to_string()],
    );
    let lines = steps_met(&dir, &format!("{other}{other}"), &first_use).expect_err("refused");
    assert_eq!(
        lines,
        [
            "workflows/t.yaml: steps[0].uses: acme/other@v1: cannot read https://github.com/acme/other",
            "workflows/t.yaml: steps[1].uses: acme/other@v1: cannot read https://github.com/acme/other",
        ]
    );
    assert_eq!(keys(&first_use), Vec::<String>::new());

    // Nothing was fetched or written.
    assert_eq!(
        fs::read_to_string(dir.join("lock.yaml")).expect("lock"),
        lock
    );
    assert!(!dir.join("cache").join("acme").join("other").exists());
}

#[test]
fn a_remote_fix_resolves_in_both_on_fail_forms_with_its_own_root() {
    let (_t, dir, root) = remote_home();
    for on_fail in [
        "    on-fail: acme/tools/prompts/fix-tag.md@v1\n",
        "    on-fail:\n      uses: acme/tools/prompts/fix-tag.md@v1\n",
    ] {
        let doc = steps_of(
            &dir,
            &format!("  - uses: prompts/ci.md\n{on_fail}    tries: 1\n"),
        )
        .expect("resolves");
        let s = &doc.steps[0];
        let fix = s.on_fail.as_ref().expect("on_fail");
        assert_eq!(
            (
                fix.uses.as_str(),
                fix.file.clone(),
                fix.root.clone(),
                fix.label.as_str()
            ),
            (
                "acme/tools/prompts/fix-tag.md@v1",
                shown(&root.join("prompts").join("fix-tag.md")),
                Some(shown(&root)),
                "1.fix-tag"
            )
        );
        assert_eq!((fix.model.as_deref(), s.root.clone()), (Some("opus"), None));
    }
}

#[test]
fn each_remote_check_line_is_given_for_its_case() {
    let (_t, dir, root) = remote_home();
    // Not locked.
    assert_eq!(
        steps_of(&dir, "  - uses: acme/other/prompts/tag.md@v1\n"),
        Err(lines(&[
            "steps[0].uses: acme/other@v1 is not locked; run theway lock acme/other@v1"
        ]))
    );
    // The file is not in the commit: never looked up in the project folder or the home.
    put(&dir.join("prompts").join("nope.md"), FIX_TAG);
    put(
        &dir.join("projects")
            .join("p")
            .join("prompts")
            .join("nope.md"),
        FIX_TAG,
    );
    assert_eq!(
        steps_of(
            &dir,
            "  - uses: prompts/ci.md\n    on-fail: acme/tools/prompts/nope.md@v1\n    tries: 1\n"
        ),
        Err(lines(&[&format!(
            "steps[0].on-fail: prompts/nope.md not found in acme/tools@v1 ({})",
            shown(&root)
        )]))
    );
    // A line of the prompt file, under the uses as written.
    put(&root.join("prompts").join("bad.md"), "no header\n");
    assert_eq!(
        steps_of(&dir, "  - uses: acme/tools/prompts/bad.md@v1\n"),
        Err(vec![
            "acme/tools/prompts/bad.md@v1: header: missing; a prompt a workflow uses starts with a --- line, YAML holding a description, and a --- line".to_string()
        ])
    );
    // A `with` key the remote prompt does not declare.
    assert_eq!(
        steps_of(&dir, &format!("{REMOTE_STEP}      nope: x\n")),
        Err(lines(&[
            "steps[0].with: acme/tools/prompts/tag.md@v1 declares no input nope"
        ]))
    );
    // Neither form.
    assert_eq!(
        steps_of(&dir, "  - uses: acme/tools/prompts/tag.yaml@v1\n"),
        Err(lines(&[&format!("steps[0].uses: {}", super::rule::USES)]))
    );
    // Locked, the commit's folder missing.
    fs::remove_dir_all(&root).expect("rm");
    assert_eq!(
        steps_of(
            &dir,
            "  - uses: prompts/ci.md\n    on-fail:\n      uses: acme/tools/prompts/fix-tag.md@v1\n    tries: 1\n"
        ),
        Err(lines(&[&format!(
            "steps[0].on-fail.uses: acme/tools@v1 is locked to {SHA} and {} is missing; run theway lock acme/tools@v1",
            shown(&root)
        )]))
    );
}

#[test]
fn the_lines_of_a_broken_lock_come_once_and_a_workflow_without_remote_uses_never_reads_it() {
    let (_t, dir, _root) = remote_home();
    put(&dir.join("lock.yaml"), "version: nope\nrepositories: {}\n");
    assert_eq!(
        steps_of(&dir, &format!("{REMOTE_STEP}{REMOTE_STEP}")),
        Err(vec![
            "lock.yaml: version: must be theway.lock/v1beta1".to_string()
        ])
    );
    let local = "  - uses: prompts/ci.md\n    on-fail: prompts/fix-ci.md\n    tries: 1\n";
    let broken = steps_of(&dir, local).expect("resolves");
    fs::remove_file(dir.join("lock.yaml")).expect("rm");
    assert_eq!(steps_of(&dir, local), Ok(broken.clone()));
    let s = &broken.steps[0];
    assert_eq!(
        (
            s.root.clone(),
            s.on_fail.as_ref().and_then(|o| o.root.clone())
        ),
        (None, None)
    );
    // A missing lock file locks nothing.
    assert_eq!(
        steps_of(&dir, REMOTE_STEP),
        Err(lines(&[
            "steps[0].uses: acme/tools@v1 is not locked; run theway lock acme/tools@v1"
        ]))
    );
}

#[test]
fn two_refs_locked_to_one_commit_share_its_file_and_each_step_keeps_its_uses_as_written() {
    let (_t, dir, root) = remote_home();
    put(
        &dir.join("lock.yaml"),
        &format!(
            "version: theway.lock/v1beta1\nrepositories:\n  acme/tools@v1:\n    sha: {SHA}\n  acme/tools@main:\n    sha: {SHA}\n"
        ),
    );
    let doc = steps_of(
        &dir,
        &format!("{REMOTE_STEP}{}", REMOTE_STEP.replace("@v1", "@main")),
    )
    .expect("resolves");
    let rows: Vec<_> = doc
        .steps
        .iter()
        .map(|s| (s.uses.as_str(), s.file.clone(), s.runs[0].label.as_str()))
        .collect();
    let file = shown(&root.join("prompts").join("tag.md"));
    assert_eq!(
        rows,
        vec![
            ("acme/tools/prompts/tag.md@v1", file.clone(), "1.tag"),
            ("acme/tools/prompts/tag.md@main", file, "2.tag"),
        ]
    );
}

// ---- A workflow of another repository by ref, and a workflow that points to one ----

const RELEASE: &str = "acme/tools/workflows/release.yaml@v1";
const RELEASE_YAML: &str = "version: theway.workflow/v1beta1
description: Tag and publish a release
inputs:
  version:
    description: v
    required: true
  channel:
    description: c
    required: true
    pattern: ^(stable|beta)$
  change:
    description: ch
runs-on: agents
steps:
  - uses: prompts/tag.md
    with:
      version: ${{ inputs.version }}
    on-fail: prompts/fix-tag.md
    tries: 1
  - uses: acme/tools/prompts/tag.md@v1
    with:
      version: ${{ inputs.channel }}
";

/// `remote_home` whose commit also holds `workflows/release.yaml`, and whose home holds a `prompts/tag.md` of its own.
fn release_home() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (t, dir, root) = remote_home();
    put(&root.join("workflows").join("release.yaml"), RELEASE_YAML);
    put(
        &dir.join("prompts").join("tag.md"),
        "---\ndescription: Home tag\nmodel: haiku\n---\n\nHome.\n",
    );
    (t, dir, root)
}

fn given(pairs: &[(&str, &str)]) -> IndexMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Resolves the workflow of a repository `written` with the `--input` values `pairs`, as lines on error.
fn by_ref(
    dir: &Path,
    written: &str,
    pairs: &[(&str, &str)],
) -> Result<crate::language::document::ResolvedWorkflow, Vec<String>> {
    resolve_workflow_ref(dir, written, &given(pairs), None).map_err(WorkflowError::lines)
}

/// Writes `workflows/rel.yaml` holding `text` and resolves it for the project `p` with the `--input` values `pairs`.
fn pointer(
    dir: &Path,
    text: &str,
    pairs: &[(&str, &str)],
) -> Result<crate::language::document::ResolvedWorkflow, Vec<String>> {
    put(&dir.join("workflows").join("rel.yaml"), text);
    resolve_workflow_file(
        dir,
        Some(&ProjectKey::of("p")),
        &WorkflowName::of("rel"),
        &given(pairs),
        None,
        None,
    )
    .map_err(WorkflowError::lines)
}

const POINTER: &str = "version: theway.workflow/v1beta1\ndescription: Release\nuses: acme/tools/workflows/release.yaml@v1\n";

#[test]
fn the_commit_of_a_workflow_by_ref_or_of_a_pointer_is_the_locked_one_and_none_for_a_local_workflow()
{
    let (_t, dir, _root) = release_home();
    let doc = by_ref(&dir, RELEASE, &[("version", "v2"), ("channel", "beta")]).expect("resolves");
    assert_eq!(doc.commit.as_deref(), Some(SHA));
    let doc = pointer(&dir, POINTER, &[("version", "v2"), ("channel", "beta")]).expect("resolves");
    assert_eq!(doc.commit.as_deref(), Some(SHA));
    // A local workflow with a step of the repository has no commit.
    let doc = steps_of(&dir, REMOTE_STEP).expect("resolves");
    assert_eq!(doc.commit, None);
    // The commit is printed, in the full and the compact document.
    let doc = by_ref(&dir, RELEASE, &[("version", "v2"), ("channel", "beta")]).expect("resolves");
    let full = serde_json::to_value(&doc).expect("json");
    assert_eq!(full.get("commit").and_then(|v| v.as_str()), Some(SHA));
    assert_eq!(
        serde_json::to_value(doc.compact())
            .expect("json")
            .get("commit")
            .and_then(|v| v.as_str()),
        Some(SHA)
    );
}

#[test]
fn a_workflow_by_ref_resolves_from_the_cache_with_its_repository_root_on_every_step_and_fix() {
    let (_t, dir, root) = release_home();
    let doc = by_ref(
        &dir,
        RELEASE,
        &[("version", "v2"), ("channel", "beta"), ("change", "add-x")],
    )
    .expect("resolves");
    let file = root.join("workflows").join("release.yaml");
    assert_eq!(
        (
            doc.name.as_str(),
            doc.file.clone(),
            doc.uses.clone(),
            doc.description.as_str()
        ),
        (RELEASE, shown(&file), None, "Tag and publish a release")
    );
    let rows: Vec<_> = doc
        .steps
        .iter()
        .map(|s| (s.uses.as_str(), s.file.clone(), s.root.clone()))
        .collect();
    let tag = shown(&root.join("prompts").join("tag.md"));
    assert_eq!(
        rows,
        vec![
            ("prompts/tag.md", tag.clone(), Some(shown(&root))),
            ("acme/tools/prompts/tag.md@v1", tag, Some(shown(&root))),
        ]
    );
    // The repository's prompts/tag.md, not the home's.
    assert_eq!(
        (
            doc.steps[0].description.as_str(),
            doc.steps[0].runs[0].prompt.as_str()
        ),
        ("Tag the release", "Tag v2, see notes/tag.md.\n")
    );
    let fix = doc.steps[0].on_fail.as_ref().expect("on_fail");
    assert_eq!(
        (fix.uses.as_str(), fix.root.clone()),
        ("prompts/fix-tag.md", Some(shown(&root)))
    );
    let compact = serde_json::to_value(doc.compact()).expect("json");
    let keys: Vec<&String> = compact.as_object().expect("map").keys().collect();
    assert_eq!(
        keys,
        [
            "name", "file", "uses", "commit", "resolved", "rules", "runs_on", "inputs", "steps"
        ]
    );
    let full = serde_json::to_value(&doc).expect("json");
    let keys: Vec<&String> = full.as_object().expect("map").keys().collect();
    assert_eq!(
        keys,
        [
            "name",
            "version",
            "description",
            "file",
            "uses",
            "commit",
            "inputs",
            "runs_on",
            "resolved",
            "rules",
            "steps"
        ]
    );
    assert_eq!(
        (full["rules"].as_u64(), compact["rules"].as_u64()),
        (Some(1), Some(1))
    );
    let input: Vec<&String> = full["inputs"]["change"]
        .as_object()
        .expect("map")
        .keys()
        .collect();
    assert_eq!(
        input,
        [
            "description",
            "required",
            "default",
            "pattern",
            "each",
            "value"
        ]
    );
}

#[test]
fn a_workflow_by_ref_gives_the_lines_of_the_lock_the_cache_and_its_own_check_under_the_ref() {
    let (_t, dir, root) = release_home();
    let no_input: &[(&str, &str)] = &[];
    assert_eq!(
        by_ref(&dir, "acme/tools/workflows/release.md@v1", no_input),
        Err(vec!["invalid workflow 'acme/tools/workflows/release.md@v1': must be a workflow name, <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>".to_string()])
    );
    assert_eq!(
        by_ref(&dir, "acme/other/workflows/release.yaml@v1", no_input),
        Err(vec!["acme/other/workflows/release.yaml@v1: acme/other@v1 is not locked; run theway lock acme/other@v1".to_string()])
    );
    assert_eq!(
        by_ref(&dir, "acme/tools/workflows/nope.yaml@v1", no_input),
        Err(vec![format!(
            "acme/tools/workflows/nope.yaml@v1: workflows/nope.yaml not found in acme/tools@v1 ({})",
            shown(&root)
        )])
    );
    assert_eq!(
        by_ref(&dir, RELEASE, &[("nope", "x")]),
        Err(vec![
            format!("--input nope: {RELEASE} declares no such input"),
            "--input version: required input is not given".to_string(),
            "--input channel: required input is not given".to_string(),
        ])
    );
    // A root `uses`, a `with` with no `uses`, and a local-form prompt the repository does not hold.
    put(
        &root.join("workflows").join("bad.yaml"),
        "version: theway.workflow/v1beta1\ndescription: b\nuses: acme/tools/workflows/release.yaml@v1\nruns-on: agents\nsteps:\n  - uses: prompts/ci.md\n",
    );
    put(
        &root.join("workflows").join("with.yaml"),
        "version: theway.workflow/v1beta1\ndescription: b\nwith:\n  a: b\nruns-on: agents\nsteps:\n  - uses: prompts/tag.md\n    with:\n      version: x\n",
    );
    let bad = "acme/tools/workflows/bad.yaml@v1";
    assert_eq!(
        by_ref(&dir, bad, no_input),
        Err(vec![
            format!("{bad}: uses: a workflow of a repository cannot use another workflow"),
            format!(
                "{bad}: steps[0].uses: prompts/ci.md not found in {}/prompts",
                shown(&root)
            ),
        ])
    );
    let with = "acme/tools/workflows/with.yaml@v1";
    assert_eq!(
        by_ref(&dir, with, no_input),
        Err(vec![format!("{with}: with: needs uses")])
    );
    fs::remove_dir_all(&root).expect("rm");
    assert_eq!(
        by_ref(&dir, RELEASE, no_input),
        Err(vec![format!(
            "{RELEASE}: acme/tools@v1 is locked to {SHA} and {} is missing; run theway lock acme/tools@v1",
            shown(&root)
        )])
    );
}

#[test]
fn a_workflow_by_name_resolves_as_its_workflows_yaml_with_the_ref_as_written() {
    let (_t, dir, root) = release_home();
    let pairs = [("version", "v2"), ("channel", "beta")];
    let short = by_ref(&dir, "acme/tools/release@v1", &pairs).expect("resolves");
    let full = by_ref(&dir, RELEASE, &pairs).expect("resolves");
    assert_eq!(
        (
            short.name.as_str(),
            &short.file,
            &short.inputs,
            &short.steps
        ),
        (
            "acme/tools/release@v1",
            &full.file,
            &full.inputs,
            &full.steps
        )
    );
    assert_eq!(
        short.file,
        shown(&root.join("workflows").join("release.yaml"))
    );
    assert_eq!(
        by_ref(&dir, "acme/tools/nope@v1", &[]),
        Err(vec![format!(
            "acme/tools/nope@v1: workflows/nope.yaml not found in acme/tools@v1 ({})",
            shown(&root)
        )])
    );
    // A pointer to the short form resolves as a pointer to the full form, with its `uses` as written.
    let preset = "with:\n  channel: stable\n  version: 2\n";
    let head = "version: theway.workflow/v1beta1\ndescription: Release\n";
    let to_short = pointer(
        &dir,
        &format!("{head}uses: acme/tools/release@v1\n{preset}"),
        &[],
    )
    .expect("resolves");
    let to_full = pointer(&dir, &format!("{POINTER}{preset}"), &[]).expect("resolves");
    assert_eq!(to_short.uses.as_deref(), Some("acme/tools/release@v1"));
    assert_eq!(
        (
            &to_short.name,
            &to_short.file,
            &to_short.inputs,
            to_short.runs_on,
            &to_short.steps
        ),
        (
            &to_full.name,
            &to_full.file,
            &to_full.inputs,
            to_full.runs_on,
            &to_full.steps
        )
    );
}

#[test]
fn a_pointer_resolves_as_its_target_with_its_own_name_file_and_description_and_its_presets() {
    let (_t, dir, _root) = release_home();
    let text = format!("{POINTER}with:\n  channel: stable\n  version: 2\n");
    let doc = pointer(&dir, &text, &[]).expect("resolves");
    assert_eq!(
        (
            doc.name.as_str(),
            doc.file.clone(),
            doc.uses.as_deref(),
            doc.description.as_str(),
            doc.resolved
        ),
        (
            "rel",
            shown(&dir.join("workflows").join("rel.yaml")),
            Some(RELEASE),
            "Release",
            true
        )
    );
    let target =
        by_ref(&dir, RELEASE, &[("version", "2"), ("channel", "stable")]).expect("resolves");
    assert_eq!((doc.runs_on, &doc.steps), (target.runs_on, &target.steps));
    let inputs: Vec<_> = doc
        .inputs
        .iter()
        .map(|(n, i)| {
            (
                n.as_str(),
                i.required,
                i.default.as_deref(),
                i.value.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        inputs,
        vec![
            ("version", false, Some("2"), Some("2")),
            ("channel", false, Some("stable"), Some("stable")),
            ("change", false, None, Some("")),
        ]
    );
    // `--input` wins over a preset.
    let over = pointer(&dir, &text, &[("channel", "beta")]).expect("resolves");
    assert_eq!(
        (
            over.inputs["channel"].value.as_deref(),
            over.steps[1].runs[0].prompt.as_str()
        ),
        (Some("beta"), "Tag beta, see notes/tag.md.\n")
    );
    // A pointer is listed with its document.
    let listed = list_workflow_files(&dir, Some(&ProjectKey::of("p")), &mut |_, _| {}, None);
    let item = listed
        .iter()
        .find(|w| w.name.as_str() == "rel")
        .expect("listed");
    assert_eq!(
        (item.errors.clone(), item.doc.as_ref()),
        (vec![], Some(&doc))
    );
}

#[test]
fn a_pointer_gives_each_of_its_lines_and_only_those_then_its_target_lines() {
    let (_t, dir, root) = release_home();
    let rel = "workflows/rel.yaml";
    let head = "version: theway.workflow/v1beta1\ndescription: Release\n";
    let cases: Vec<(String, Vec<String>)> = vec![
        (
            format!("{head}uses: acme/tools/workflows/release.md@v1\n"),
            vec![format!(
                "{rel}: uses: must be <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>"
            )],
        ),
        (
            format!("{POINTER}runs-on: agents\ninputs: {{}}\nsteps: []\n"),
            vec![
                format!("{rel}: runs-on: refused together with uses"),
                format!("{rel}: inputs: refused together with uses"),
                format!("{rel}: steps: refused together with uses"),
            ],
        ),
        (
            format!("{head}runs-on: agents\nsteps:\n  - uses: prompts/ci.md\nwith:\n  a: b\n"),
            vec![format!("{rel}: with: needs uses")],
        ),
        (
            format!("{head}uses: acme/other/workflows/release.yaml@v1\n"),
            vec![format!(
                "{rel}: uses: acme/other@v1 is not locked; run theway lock acme/other@v1"
            )],
        ),
        (
            format!("{head}uses: acme/tools/workflows/nope.yaml@v1\n"),
            vec![format!(
                "{rel}: uses: workflows/nope.yaml not found in acme/tools@v1 ({})",
                shown(&root)
            )],
        ),
        (
            format!("{POINTER}with: [a]\n"),
            vec![format!(
                "{rel}: with: must be a map of input name to a value"
            )],
        ),
        (
            format!("{POINTER}with:\n  nope: x\n"),
            vec![format!("{rel}: with: {RELEASE} declares no input nope")],
        ),
        (
            format!("{POINTER}with:\n  version:\n  channel: ''\n  change: [a]\n"),
            ["version", "channel", "change"]
                .iter()
                .map(|k| {
                    format!("{rel}: with.{k}: must be a non-empty string, a number or a boolean")
                })
                .collect(),
        ),
        (
            format!(
                "{POINTER}with:\n  version: ${{{{ inputs.version }}}}\n  channel: x-${{{{ matrix.c }}}}\n"
            ),
            vec![
                format!("{rel}: with.version: a reference is not allowed here"),
                format!("{rel}: with.channel: a reference is not allowed here"),
            ],
        ),
        (
            format!("{POINTER}with:\n  change: Not-An-Id\n  channel: nightly\n"),
            vec![format!("{rel}: with.channel: must match ^(stable|beta)$")],
        ),
        (
            format!("{POINTER}default: true\n"),
            vec![format!("{rel}: default: unknown key")],
        ),
        (
            "version: theway.workflow/v1beta1\nuses: x\nnope: 1\n".to_string(),
            vec![
                format!(
                    "{rel}: uses: must be <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>"
                ),
                format!("{rel}: nope: unknown key"),
                format!("{rel}: description: must be a non-empty string"),
            ],
        ),
    ];
    for (text, want) in cases {
        assert_eq!(pointer(&dir, &text, &[]), Err(want), "{text}");
    }
    // `--input` lines name the pointer.
    assert_eq!(
        pointer(&dir, POINTER, &[("nope", "x")]),
        Err(vec![
            format!("--input nope: {rel} declares no such input"),
            "--input version: required input is not given".to_string(),
            "--input channel: required input is not given".to_string(),
        ])
    );
    // A pointer with no line of its own gives its target's lines, under the target's ref; a pointer to a pointer is
    // refused there, on its `uses` alone.
    put(
        &root.join("workflows").join("ptr.yaml"),
        &format!("{POINTER}with:\n  version: x\n"),
    );
    let ptr = "acme/tools/workflows/ptr.yaml@v1";
    assert_eq!(
        pointer(&dir, &format!("{head}uses: {ptr}\n"), &[]),
        Err(vec![format!(
            "{ptr}: uses: a workflow of a repository cannot use another workflow"
        )])
    );
    // A broken lock file gives its own lines in place of the not-locked line.
    put(&dir.join("lock.yaml"), "version: nope\nrepositories: {}\n");
    assert_eq!(
        pointer(&dir, POINTER, &[]),
        Err(vec![
            "lock.yaml: version: must be theway.lock/v1beta1".to_string()
        ])
    );
    // The commit folder missing.
    put(
        &dir.join("lock.yaml"),
        &format!("version: theway.lock/v1beta1\nrepositories:\n  acme/tools@v1:\n    sha: {SHA}\n"),
    );
    fs::remove_dir_all(&root).expect("rm");
    assert_eq!(
        pointer(&dir, POINTER, &[]),
        Err(vec![format!(
            "{rel}: uses: acme/tools@v1 is locked to {SHA} and {} is missing; run theway lock acme/tools@v1",
            shown(&root)
        )])
    );
}

// ---- A lock entry that holds a local folder ----

/// A fixture home with `acme/tools@v1` locked to a folder outside it, holding the files of `release_home`'s commit;
/// returns the folder too. The lock is written by theway, so a Windows path is quoted as it needs.
fn folder_home() -> (tempfile::TempDir, tempfile::TempDir, PathBuf, PathBuf) {
    let (t, dir) = fixture_home();
    let src = tempfile::Builder::new()
        .prefix("theway-src-")
        .tempdir()
        .expect("temp dir");
    let root = src.path().to_path_buf();
    put(&root.join("prompts").join("tag.md"), TAG);
    put(&root.join("prompts").join("fix-tag.md"), FIX_TAG);
    put(&root.join("workflows").join("release.yaml"), RELEASE_YAML);
    let mut lock = crate::lock::file::Lock::default();
    lock.insert(
        crate::lock::refs::RepoRef::parse("acme/tools@v1").expect("ref"),
        crate::lock::file::Pin::Path(root.clone()),
    );
    let held = crate::lock::guard::HomeLock::acquire(&dir, &mut |_| {}).expect("held");
    crate::lock::file::write_lock(&dir, &held, &lock).expect("lock");
    (t, src, dir, root)
}

fn folders_of(doc: &crate::language::document::ResolvedWorkflow) -> Vec<(String, String)> {
    doc.folders
        .iter()
        .map(|(k, d)| (k.clone(), shown(d)))
        .collect()
}

#[test]
fn a_folder_entry_is_the_root_of_a_step_and_a_fix_read_in_place_and_recorded_once() {
    let (_t, _src, dir, root) = folder_home();
    let steps = format!(
        "{REMOTE_STEP}    on-fail: acme/tools/prompts/fix-tag.md@v1\n    tries: 1\n{REMOTE_STEP}"
    );
    let doc = steps_of(&dir, &steps).expect("resolves");
    let s = &doc.steps[0];
    let fix = s.on_fail.as_ref().expect("on_fail");
    assert_eq!(
        (
            s.file.clone(),
            s.root.clone(),
            fix.file.clone(),
            fix.root.clone()
        ),
        (
            shown(&root.join("prompts").join("tag.md")),
            Some(shown(&root)),
            shown(&root.join("prompts").join("fix-tag.md")),
            Some(shown(&root)),
        )
    );
    assert_eq!(
        folders_of(&doc),
        vec![("acme/tools@v1".to_string(), shown(&root))]
    );
    // The next resolution reads the folder as it is then.
    put(
        &root.join("prompts").join("tag.md"),
        &TAG.replace("Tag ${{ inputs.version }}", "Edited ${{ inputs.version }}"),
    );
    let doc = steps_of(&dir, &steps).expect("resolves");
    assert_eq!(
        doc.steps[0].runs[0].prompt,
        "Edited v2, see notes/tag.md.\n"
    );
    // A workflow that reads no folder records none.
    let doc = steps_of(&dir, "  - uses: prompts/ci.md\n").expect("resolves");
    assert!(doc.folders.is_empty());
}

#[test]
fn a_folder_entry_is_the_root_of_a_workflow_by_ref_and_of_a_pointer() {
    let (_t, _src, dir, root) = folder_home();
    let doc = by_ref(&dir, RELEASE, &[("version", "v2"), ("channel", "beta")]).expect("resolves");
    assert_eq!(
        (doc.file.clone(), doc.steps[0].root.clone()),
        (
            shown(&root.join("workflows").join("release.yaml")),
            Some(shown(&root))
        )
    );
    assert_eq!(
        folders_of(&doc),
        vec![("acme/tools@v1".to_string(), shown(&root))]
    );
    // An entry that holds a folder has no commit.
    assert_eq!(doc.commit, None);
    let doc = pointer(
        &dir,
        &format!("{POINTER}with:\n  channel: stable\n"),
        &[("version", "v2")],
    )
    .expect("resolves");
    assert_eq!(
        (doc.uses.as_deref(), doc.steps[1].root.clone()),
        (Some(RELEASE), Some(shown(&root)))
    );
    assert_eq!(
        folders_of(&doc),
        vec![("acme/tools@v1".to_string(), shown(&root))]
    );
}

#[test]
fn a_folder_entry_gives_the_gone_folder_line_and_the_not_found_line_with_the_folder_as_root() {
    let (_t, _src, dir, root) = folder_home();
    let no_input: &[(&str, &str)] = &[];
    assert_eq!(
        steps_of(&dir, "  - uses: acme/tools/prompts/nope.md@v1\n"),
        Err(vec![format!(
            "workflows/t.yaml: steps[0].uses: prompts/nope.md not found in acme/tools@v1 ({})",
            shown(&root)
        )])
    );
    assert_eq!(
        by_ref(&dir, "acme/tools/workflows/nope.yaml@v1", no_input),
        Err(vec![format!(
            "acme/tools/workflows/nope.yaml@v1: workflows/nope.yaml not found in acme/tools@v1 ({})",
            shown(&root)
        )])
    );
    fs::remove_dir_all(&root).expect("rm");
    let gone = format!("acme/tools@v1 uses {}, which is not a folder", shown(&root));
    assert_eq!(
        steps_of(
            &dir,
            "  - uses: prompts/ci.md\n    on-fail:\n      uses: acme/tools/prompts/fix-tag.md@v1\n    tries: 1\n"
        ),
        Err(vec![format!(
            "workflows/t.yaml: steps[0].on-fail.uses: {gone}"
        )])
    );
    assert_eq!(
        by_ref(&dir, RELEASE, no_input),
        Err(vec![format!("{RELEASE}: {gone}")])
    );
    assert_eq!(
        pointer(&dir, POINTER, no_input),
        Err(vec![format!("workflows/rel.yaml: uses: {gone}")])
    );
}

#[test]
fn a_default_copy_is_an_ordinary_file_rejected_for_its_name_like_any_dotted_stem() {
    let t = tempfile::tempdir().expect("temp dir");
    let dir = t.path().to_path_buf();
    for name in ["ok.yaml", "x.default.yaml", "x.y.yaml"] {
        put(&dir.join("workflows").join(name), "description: x\n");
    }
    let mut warned = Vec::new();
    let listed = list_workflow_files(
        &dir,
        None,
        &mut |rel, why| warned.push(format!("{rel}: {why}")),
        None,
    );
    assert_eq!(
        listed.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
        ["ok"]
    );
    let rel = |name: &str| shown(&Path::new("workflows").join(name));
    assert_eq!(
        warned,
        [
            format!("{}: not a valid workflow name", rel("x.default.yaml")),
            format!("{}: not a valid workflow name", rel("x.y.yaml")),
        ]
    );
}
