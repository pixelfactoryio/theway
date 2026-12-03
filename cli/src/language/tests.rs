use indexmap::IndexMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ids::{Kind, ProjectKey, StepFileName, WorkflowName};
use crate::language::resolve::WorkflowError;
use crate::language::{
    Scope, list_prompt_files, list_workflow_files, marked_path, resolve_workflow_file,
};
use crate::step_files::{dirs_of, file_of, searched};

/// The shipped `plugin/home`.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("plugin")
        .join("home")
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

/// A home whose `workflows/` and `prompts/` are copies of the shipped ones in `plugin/home/`.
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
                w.default,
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
                false,
                None,
                vec![]
            ),
            (
                "develop",
                Scope::Global,
                Some(
                    "The tasks done inline in your session, on the working tree, nothing committed"
                ),
                true,
                None,
                vec![]
            ),
            (
                "engineering",
                Scope::Global,
                Some("Investigate a request and write its spec and tasks, then review them"),
                false,
                None,
                vec![]
            ),
            (
                "engineering-light",
                Scope::Global,
                Some("A short spec and 1 to 3 tasks, reviewed by one grounding critic"),
                false,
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
            old.default,
            old.error.as_deref(),
            old.errors.clone(),
            old.doc.is_none()
        ),
        (
            Scope::Global,
            Some("Old"),
            false,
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
            None
        ),
        Err(WorkflowError::Lines(vec![format!(
            "workflows/nope.yaml: not found in {}",
            dir.join("workflows").to_string_lossy()
        )]))
    );
    assert_eq!(
        marked_path(None, &WorkflowName::of("agents"), Scope::Global),
        "workflows/agents.yaml"
    );
    assert_eq!(
        marked_path(
            Some(&ProjectKey::of("p")),
            &WorkflowName::of("agents"),
            Scope::Global
        ),
        "workflows/agents.yaml"
    );
    assert_eq!(
        marked_path(
            Some(&ProjectKey::of("p")),
            &WorkflowName::of("agents"),
            Scope::Project
        ),
        "projects/p/workflows/agents.yaml"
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
        resolve_workflow_file(&dir, None, &WorkflowName::of("t"), &IndexMap::new(), None)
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
