use std::fs;
use std::path::{Path, PathBuf};

use super::{Op, SHIPPED_DIRS, Snapshot, Step, apply, enable_standards, init, plan, resolve};
use crate::assets::{MANIFEST, Manifest, shipped, shipped_names};
use crate::store::files::sha256;

const HOME: &str = "/h";
const STD: &str = "standards/develop.md";
const STD_DEFAULT: &str = "standards/develop.default.md";
const TPL: &str = "templates/tech-stack-template.md";
const WF: &str = "workflows/develop.yaml";
const WF_DEFAULT: &str = "workflows/develop.default.yaml";
const KEPT_CONFIG: &str = "Kept existing config.yaml (shipped defaults: config.default.yaml)\n";

fn initialized() -> String {
    format!("Initialized {HOME}\n")
}

/// Every shipped file, by path relative to the home, in the order `plan` writes them.
fn shipped_rels() -> Vec<String> {
    SHIPPED_DIRS
        .iter()
        .flat_map(|sd| {
            shipped_names(sd.dir, sd.ext)
                .into_iter()
                .map(move |n| format!("{}/{n}", sd.dir))
        })
        .collect()
}

/// The manifest of every shipped file.
fn full_manifest() -> Manifest {
    shipped_rels()
        .into_iter()
        .map(|rel| {
            let hash = sha256(&shipped(&rel));
            (rel, hash)
        })
        .collect()
}

/// A home with nothing in it.
fn fresh() -> Snapshot {
    Snapshot {
        home: PathBuf::from(HOME),
        ..Snapshot::default()
    }
}

/// A home as an install leaves it: `config.yaml`, every shipped file as shipped, and their manifest.
fn installed() -> Snapshot {
    let mut snap = fresh();
    snap.manifest = Some(full_manifest());
    snap.files.insert("config.yaml".to_string(), None);
    for rel in shipped_rels() {
        let bytes = shipped(&rel);
        snap.files.insert(rel, Some(bytes));
    }
    snap
}

fn put(snap: &mut Snapshot, rel: &str, text: &str) {
    snap.files
        .insert(rel.to_string(), Some(text.as_bytes().to_vec()));
}

fn unlist(snap: &mut Snapshot, rel: &str) {
    snap.manifest.as_mut().expect("manifest").remove(rel);
}

fn list(snap: &mut Snapshot, rel: &str, text: &str) {
    snap.manifest
        .as_mut()
        .expect("manifest")
        .insert(rel.to_string(), sha256(text.as_bytes()));
}

fn default_entry(snap: &mut Snapshot, dir: &str, file: &str, is_file: bool) {
    snap.defaults
        .entry(dir.to_string())
        .or_default()
        .push((file.to_string(), is_file));
}

fn at(rel: &str) -> PathBuf {
    Path::new(HOME).join(rel)
}

fn lines(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Line(l) => Some(l.clone()),
            Step::Op(_) => None,
        })
        .collect()
}

/// The operations on `rel`, in order: `write <text>`, `remove` or `remove if any`.
fn on(steps: &[Step], rel: &str) -> Vec<String> {
    let path = at(rel);
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Op(Op::Write(p, data)) if *p == path => {
                Some(format!("write {}", String::from_utf8_lossy(data)))
            }
            Step::Op(Op::Remove(p)) if *p == path => Some("remove".to_string()),
            Step::Op(Op::RemoveIfAny(p)) if *p == path => Some("remove if any".to_string()),
            _ => None,
        })
        .collect()
}

/// `write <the shipped text of rel>`.
fn write_shipped(rel: &str) -> String {
    format!("write {}", String::from_utf8_lossy(&shipped(rel)))
}

/// The manifest the plan writes.
fn manifest_of(steps: &[Step]) -> Manifest {
    let path = at(MANIFEST);
    let text = steps
        .iter()
        .find_map(|s| match s {
            Step::Op(Op::Write(p, data)) if *p == path => Some(data.clone()),
            _ => None,
        })
        .expect("a manifest write");
    serde_json::from_slice(&text).expect("JSON")
}

/// The paths of every write and removal of the plan.
fn touched(steps: &[Step]) -> Vec<PathBuf> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Op(Op::Write(p, _) | Op::Remove(p) | Op::RemoveIfAny(p)) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn enable_standards_turns_on_only_the_keys_given_and_keeps_every_other_byte() {
    let text = String::from_utf8(shipped("config.yaml")).expect("UTF-8");
    let keys = ["sre".to_string(), "quality".to_string()];
    let expected = text
        .replace("  sre:\n    enabled: false", "  sre:\n    enabled: true")
        .replace(
            "  quality:\n    enabled: false",
            "  quality:\n    enabled: true",
        );
    assert_ne!(expected, text);
    assert_eq!(enable_standards(&text, &keys), expected);
    assert_eq!(enable_standards(&text, &[]), text);
    assert_eq!(enable_standards(&text, &["nope".to_string()]), text);
}

// install.test.ts: "install keeps an existing config.yaml and writes config.default.yaml"
#[test]
fn an_existing_config_yaml_is_kept_and_config_default_yaml_written() {
    let mut snap = fresh();
    snap.files.insert("config.yaml".to_string(), None);
    let steps = plan(&snap, &[]);
    assert_eq!(
        steps[..3],
        [
            Step::Op(Op::CreateDir(PathBuf::from(HOME))),
            Step::Op(Op::Write(at("config.default.yaml"), shipped("config.yaml"))),
            Step::Line(KEPT_CONFIG.to_string()),
        ]
    );
    assert_eq!(on(&steps, "config.yaml"), Vec::<String>::new());
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
}

// "install into a fresh home writes every shipped file and a manifest of their hashes"
#[test]
fn a_fresh_home_gets_every_shipped_file_in_order_and_their_manifest() {
    let steps = plan(&fresh(), &[]);
    let mut expected = vec![
        Step::Op(Op::CreateDir(PathBuf::from(HOME))),
        Step::Op(Op::Write(at("config.default.yaml"), shipped("config.yaml"))),
        Step::Op(Op::Write(at("config.yaml"), shipped("config.yaml"))),
    ];
    for sd in &SHIPPED_DIRS {
        expected.push(Step::Op(Op::CreateDir(at(sd.dir))));
        for name in shipped_names(sd.dir, sd.ext) {
            let rel = format!("{}/{name}", sd.dir);
            let stem = name.strip_suffix(sd.ext).expect("ext");
            expected.push(Step::Op(Op::Write(at(&rel), shipped(&rel))));
            expected.push(Step::Op(Op::RemoveIfAny(at(&format!(
                "{}/{stem}.default{}",
                sd.dir, sd.ext
            )))));
        }
    }
    let manifest = crate::assets::manifest_text(&full_manifest());
    expected.push(Step::Op(Op::Write(at(MANIFEST), manifest.into_bytes())));
    expected.push(Step::Line(initialized()));
    assert_eq!(steps, expected);
    assert!(!shipped_rels().contains(&"prompts/tasks-template.md".to_string()));
}

// "install writes commits.md and git-host.md, keeps an edited one with its .default.md, and theway workflow resolves"
#[test]
fn an_edited_standard_is_kept_with_the_shipped_one_next_to_it() {
    let mut snap = installed();
    put(&mut snap, "standards/git-host.md", "# GitLab\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            "Kept your edited standards/git-host.md (shipped version: standards/git-host.default.md)\n"
                .to_string(),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, "standards/git-host.md"), Vec::<String>::new());
    assert_eq!(
        on(&steps, "standards/git-host.default.md"),
        [write_shipped("standards/git-host.md")]
    );
    assert_eq!(
        on(&steps, "standards/commits.md"),
        Vec::<String>::new(),
        "an unchanged file is not written"
    );
}

// "install removes an unedited prompts/tasks-template.md and keeps an edited one"
#[test]
fn a_prompt_no_longer_shipped_is_removed_when_unedited_and_kept_when_edited() {
    let rel = "prompts/tasks-template.md";
    let mut snap = installed();
    list(&mut snap, rel, "# old\n");
    put(&mut snap, rel, "# old\n");
    let steps = plan(&snap, &[]);
    assert_eq!(on(&steps, rel), ["remove"]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Removed {rel}: theway no longer ships it\n"),
            initialized(),
        ]
    );
    assert!(!manifest_of(&steps).contains_key(rel));

    put(&mut snap, rel, "# mine\n");
    let steps = plan(&snap, &[]);
    assert_eq!(on(&steps, rel), Vec::<String>::new());
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!(
                "Kept your edited {rel}: theway no longer ships it, so it is now one of your prompts\n"
            ),
            initialized(),
        ]
    );
}

// "install keeps a user's own authority.md unrecorded, and theway authority prints the shipped one"
#[test]
fn a_users_own_authority_md_is_kept_unrecorded_with_or_without_a_manifest() {
    let rel = "standards/authority.md";
    let own = "---\napplies_to: [engineering]\n---\n# My own rules\n";
    let kept = "Kept your standards/authority.md: theway now ships a file with that name (its version: standards/authority.default.md)\n";
    let mut snap = installed();
    unlist(&mut snap, rel);
    put(&mut snap, rel, own);
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [KEPT_CONFIG.to_string(), kept.to_string(), initialized()]
    );
    assert_eq!(on(&steps, rel), Vec::<String>::new());
    assert_eq!(
        on(&steps, "standards/authority.default.md"),
        [write_shipped(rel)]
    );
    assert!(!manifest_of(&steps).contains_key(rel));

    snap.manifest = None;
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [KEPT_CONFIG.to_string(), kept.to_string(), initialized()]
    );
    let manifest = manifest_of(&steps);
    assert!(!manifest.contains_key(rel));
    for other in shipped_rels().into_iter().filter(|r| r != rel) {
        assert!(manifest.contains_key(&other), "{other}");
    }
}

// "install names a kept edited standard or prompt that still names tasks.md"
#[test]
fn a_kept_edited_standard_or_prompt_that_names_tasks_md_gets_a_line() {
    let implement = "prompts/implement.md";
    let review = "prompts/review.md";
    let mut snap = installed();
    put(&mut snap, STD, "# Mine\n\nTick `- [x] N.` in tasks.md.\n");
    let text = format!(
        "{}\nTick tasks.md.\n",
        String::from_utf8_lossy(&shipped(implement))
    );
    put(&mut snap, implement, &text);
    let text = format!("{}\nMine.\n", String::from_utf8_lossy(&shipped(review)));
    put(&mut snap, review, &text);
    assert_eq!(
        lines(&plan(&snap, &[])),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {STD} (shipped version: {STD_DEFAULT})\n"),
            format!(
                "{STD} still names tasks.md: theway now keeps tasks in change.yaml; compare it with {STD_DEFAULT}\n"
            ),
            "Kept your edited prompts/implement.md (shipped version: prompts/implement.default.md)\n"
                .to_string(),
            "prompts/implement.md still names tasks.md: theway now keeps tasks in change.yaml; compare it with prompts/implement.default.md\n"
                .to_string(),
            "Kept your edited prompts/review.md (shipped version: prompts/review.default.md)\n"
                .to_string(),
            initialized(),
        ]
    );

    let mut snap = installed();
    unlist(&mut snap, "standards/quality.md");
    put(
        &mut snap,
        "standards/quality.md",
        "# Mine\n\nSee tasks.md.\n",
    );
    assert_eq!(
        lines(&plan(&snap, &[])),
        [
            KEPT_CONFIG.to_string(),
            "Kept your standards/quality.md: theway now ships a file with that name (its version: standards/quality.default.md)\n"
                .to_string(),
            initialized(),
        ]
    );
}

/// The line that says a kept workflow is not the current version.
fn not_current(rel: &str, default: &str) -> String {
    format!(
        "{rel} is not a theway.workflow/v1beta1 file, so theway does not read it: rewrite it from {default}\n"
    )
}

// "install keeps an edited develop.yaml with develop.default.yaml next to it, and updates it once reverted"
#[test]
fn an_edited_workflow_is_kept_and_its_shipped_copy_removed_once_reverted() {
    let mut snap = installed();
    put(&mut snap, WF, "steps:\n  - implement:\n  - pr:\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {WF} (shipped version: {WF_DEFAULT})\n"),
            not_current(WF, WF_DEFAULT),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, WF), Vec::<String>::new());
    assert_eq!(on(&steps, WF_DEFAULT), [write_shipped(WF)]);
    assert_eq!(manifest_of(&steps).get(WF), Some(&sha256(&shipped(WF))));

    let mut snap = installed();
    default_entry(&mut snap, "workflows", "develop.default.yaml", true);
    let steps = plan(&snap, &[]);
    assert_eq!(on(&steps, WF), Vec::<String>::new());
    assert_eq!(on(&steps, WF_DEFAULT), ["remove if any"]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
}

// "install keeps an edited workflow of another version and says it is not the current version"
#[test]
fn an_edited_workflow_of_another_version_is_kept_with_the_not_current_line() {
    let mut snap = installed();
    let edited = String::from_utf8_lossy(&shipped(WF)).replace(
        "version: theway.workflow/v1beta1",
        "version: theway.workflow/v1beta",
    );
    put(&mut snap, WF, &edited);
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {WF} (shipped version: {WF_DEFAULT})\n"),
            not_current(WF, WF_DEFAULT),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, WF), Vec::<String>::new());
}

// "install keeps a user workflow and prompt with a shipped name, and removes an unedited one theway stops shipping"
#[test]
fn user_files_with_a_shipped_name_are_kept_retired_files_removed_or_kept_and_orphans_removed() {
    let lens = "prompts/correctness.md";
    let gone = "prompts/old.md";
    let edited = "workflows/old.yaml";
    let mut snap = installed();
    unlist(&mut snap, lens);
    unlist(&mut snap, WF);
    list(&mut snap, gone, "# old\n");
    list(&mut snap, edited, "steps: []\n");
    put(&mut snap, lens, "# my correctness\n");
    put(&mut snap, WF, "steps:\n  - implement:\n");
    put(&mut snap, gone, "# old\n");
    put(&mut snap, edited, "steps:\n  - implement:\n");
    default_entry(&mut snap, "prompts", "orphan.default.md", true);
    default_entry(&mut snap, "workflows", "orphan.default.yaml", true);
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!(
                "Kept your {WF}: theway now ships a file with that name (its version: {WF_DEFAULT})\n"
            ),
            format!(
                "Kept your edited {edited}: theway no longer ships it, so it is now one of your workflows\n"
            ),
            format!(
                "Kept your {lens}: theway now ships a file with that name (its version: prompts/correctness.default.md)\n"
            ),
            format!("Removed {gone}: theway no longer ships it\n"),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, lens), Vec::<String>::new());
    assert_eq!(on(&steps, gone), ["remove"]);
    assert_eq!(on(&steps, edited), Vec::<String>::new());
    assert_eq!(on(&steps, "prompts/orphan.default.md"), ["remove if any"]);
    assert_eq!(
        on(&steps, "workflows/orphan.default.yaml"),
        ["remove if any"]
    );
    let manifest = manifest_of(&steps);
    assert!(!manifest.contains_key(lens));
    assert!(!manifest.contains_key(gone));
}

// "install keeps an edited v1 agents workflow with the v1beta1 one next to it"
#[test]
fn an_edited_v1_workflow_is_kept_with_the_v1beta1_one_next_to_it() {
    let rel = "workflows/agents.yaml";
    let default = "workflows/agents.default.yaml";
    let mut snap = installed();
    put(
        &mut snap,
        rel,
        "version: theway.workflow/v1\ndescription: Implement, review and open the PR through agents\ninput: changes\nsteps:\n  - implement:\n  - review:\n  - pr:\n  - mine:\n",
    );
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {rel} (shipped version: {default})\n"),
            not_current(rel, default),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, default), [write_shipped(rel)]);
}

// "install says when a kept edited prompt has no header while the shipped one has"
#[test]
fn a_kept_edited_prompt_with_no_header_gets_a_line() {
    let triage = "# Triage\n\nJudge the findings.\n";
    let mut snap = installed();
    put(&mut snap, "prompts/triage.md", triage);
    let ci = format!(
        "{}\nMine.\n",
        String::from_utf8_lossy(&shipped("prompts/ci.md"))
    );
    put(&mut snap, "prompts/ci.md", &ci);
    let wf = format!("{}# mine\n", String::from_utf8_lossy(&shipped(WF)));
    put(&mut snap, WF, &wf);
    list(
        &mut snap,
        "prompts/triage.md",
        &triage.replace("Judge", "Check"),
    );
    assert_eq!(
        lines(&plan(&snap, &[])),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {WF} (shipped version: {WF_DEFAULT})\n"),
            "Kept your edited prompts/ci.md (shipped version: prompts/ci.default.md)\n".to_string(),
            "Kept your edited prompts/triage.md (shipped version: prompts/triage.default.md)\n"
                .to_string(),
            "prompts/triage.md has no header, so the workflows that use it fail: merge your edits into prompts/triage.default.md and replace it\n"
                .to_string(),
            initialized(),
        ]
    );
}

// "install removes an unedited standard no longer shipped, keeps an edited one, and keeps the user's config.yaml"
#[test]
fn a_standard_no_longer_shipped_is_removed_when_unedited_kept_when_edited_and_its_orphan_removed() {
    let gone = "standards/architecture-principles.md";
    let edited = "standards/old-rules.md";
    let orphan = "standards/old-rules.default.md";
    let mut snap = installed();
    put(&mut snap, gone, "# architecture principles\n");
    put(&mut snap, edited, "# my old rules\n");
    default_entry(&mut snap, "standards", "old-rules.default.md", true);
    list(&mut snap, gone, "# architecture principles\n");
    list(&mut snap, edited, "# old rules\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Removed {gone}: theway no longer ships it\n"),
            format!(
                "Kept your edited {edited}: theway no longer ships it, so it is now one of your standards\n"
            ),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, gone), ["remove"]);
    assert_eq!(on(&steps, edited), Vec::<String>::new());
    assert_eq!(on(&steps, orphan), ["remove if any"]);
    assert_eq!(on(&steps, "config.yaml"), Vec::<String>::new());
    assert_eq!(
        on(&steps, "config.default.yaml"),
        [write_shipped("config.yaml")]
    );
    let manifest = manifest_of(&steps);
    assert!(!manifest.contains_key(gone));
    assert!(!manifest.contains_key(edited));

    // The next install: the manifest no longer lists them.
    let mut again = installed();
    put(&mut again, edited, "# my old rules\n");
    assert_eq!(
        lines(&plan(&again, &[])),
        [KEPT_CONFIG.to_string(), initialized()]
    );
}

// "install leaves a template no longer shipped untouched"
#[test]
fn a_template_no_longer_shipped_is_left_untouched_and_unrecorded() {
    let old = "templates/old-template.md";
    let mut snap = installed();
    put(&mut snap, old, "# old template\n");
    list(&mut snap, old, "# old template\n");
    let steps = plan(&snap, &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, old), Vec::<String>::new());
    assert!(!manifest_of(&steps).contains_key(old));
}

// "install updates an unedited file whose shipped version changed"
#[test]
fn an_unedited_file_whose_shipped_version_changed_is_updated() {
    let mut snap = installed();
    put(&mut snap, STD, "# old shipped develop\n");
    list(&mut snap, STD, "# old shipped develop\n");
    let steps = plan(&snap, &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, STD), [write_shipped(STD)]);
    assert_eq!(on(&steps, STD_DEFAULT), ["remove if any"]);
    assert_eq!(manifest_of(&steps).get(STD), Some(&sha256(&shipped(STD))));
}

// "install keeps an edited file and writes the shipped version next to it"
#[test]
fn an_edited_file_is_kept_byte_for_byte_with_the_shipped_version_next_to_it() {
    let mut snap = installed();
    put(&mut snap, STD, "# my develop\r\nwith my rules\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {STD} (shipped version: {STD_DEFAULT})\n"),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, STD), Vec::<String>::new());
    assert_eq!(on(&steps, STD_DEFAULT), [write_shipped(STD)]);
    assert_eq!(manifest_of(&steps).get(STD), Some(&sha256(&shipped(STD))));
}

// "install over a home without a manifest backs up a differing template, then follows the manifest"
#[test]
fn without_a_manifest_a_differing_template_is_backed_up_then_kept_once_recorded() {
    let mut snap = fresh();
    put(&mut snap, TPL, "# my spec template\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            format!("Replaced {TPL}; your previous version is in {TPL}.bak\n"),
            initialized(),
        ]
    );
    assert_eq!(
        on(&steps, &format!("{TPL}.bak")),
        ["write # my spec template\n"]
    );
    assert_eq!(on(&steps, TPL), [write_shipped(TPL)]);
    assert_eq!(manifest_of(&steps).get(TPL), Some(&sha256(&shipped(TPL))));

    let default = "templates/tech-stack-template.default.md";
    let mut again = installed();
    put(&mut again, TPL, "# my spec template again\n");
    put(&mut again, &format!("{TPL}.bak"), "# my spec template\n");
    let steps = plan(&again, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Kept your edited {TPL} (shipped version: {default})\n"),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, TPL), Vec::<String>::new());
    assert_eq!(on(&steps, &format!("{TPL}.bak")), Vec::<String>::new());
    assert_eq!(on(&steps, default), [write_shipped(TPL)]);
}

/// A home whose `standards/develop.md` was kept edited, so `standards/develop.default.md` is next to it.
fn with_stale_copy() -> Snapshot {
    let mut snap = installed();
    default_entry(&mut snap, "standards", "develop.default.md", true);
    snap
}

// "install removes the stale shipped copy once an edit is reverted to the shipped content"
#[test]
fn the_stale_shipped_copy_is_removed_once_an_edit_is_reverted_to_the_recorded_content() {
    let mut snap = with_stale_copy();
    put(&mut snap, STD, "# old shipped develop\n");
    list(&mut snap, STD, "# old shipped develop\n");
    let steps = plan(&snap, &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, STD), [write_shipped(STD)]);
    assert_eq!(on(&steps, STD_DEFAULT), ["remove if any"]);
}

// "install removes the stale shipped copy once an edit is reverted to the current shipped content"
#[test]
fn the_stale_shipped_copy_is_removed_once_an_edit_is_reverted_to_the_current_content() {
    let steps = plan(&with_stale_copy(), &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, STD), Vec::<String>::new());
    assert_eq!(on(&steps, STD_DEFAULT), ["remove if any"]);
}

// "install removes the stale shipped copy once an edited file is deleted"
#[test]
fn the_stale_shipped_copy_is_removed_once_the_edited_file_is_deleted() {
    let mut snap = with_stale_copy();
    snap.files.remove(STD);
    let steps = plan(&snap, &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, STD), [write_shipped(STD)]);
    assert_eq!(on(&steps, STD_DEFAULT), ["remove if any"]);
}

// "install backs up a differing file the manifest has no entry for"
#[test]
fn a_differing_template_the_manifest_does_not_list_is_backed_up() {
    let mut snap = installed();
    unlist(&mut snap, TPL);
    put(&mut snap, TPL, "# my spec template\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Replaced {TPL}; your previous version is in {TPL}.bak\n"),
            initialized(),
        ]
    );
    assert_eq!(
        on(&steps, &format!("{TPL}.bak")),
        ["write # my spec template\n"]
    );
    assert_eq!(on(&steps, TPL), [write_shipped(TPL)]);
    assert_eq!(manifest_of(&steps).get(TPL), Some(&sha256(&shipped(TPL))));
}

// "install keeps an existing differing backup and writes the next free one"
#[test]
fn a_backup_goes_to_bak_when_free_or_equal_else_the_next_free_bak_n() {
    let bak = format!("{TPL}.bak");
    let mut snap = fresh();
    put(&mut snap, &bak, "# earlier edit\n");
    put(&mut snap, TPL, "# my spec template\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            format!("Replaced {TPL}; your previous version is in {TPL}.bak.1\n"),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, &bak), Vec::<String>::new());
    assert_eq!(
        on(&steps, &format!("{bak}.1")),
        ["write # my spec template\n"]
    );
    assert_eq!(on(&steps, TPL), [write_shipped(TPL)]);

    // `.bak.1` taken too: `.bak.2`.
    snap.files.insert(format!("{bak}.1"), None);
    assert_eq!(
        lines(&plan(&snap, &[]))[0],
        format!("Replaced {TPL}; your previous version is in {TPL}.bak.2\n")
    );
    // A `.bak` that holds the current text already is reused.
    put(&mut snap, &bak, "# my spec template\n");
    assert_eq!(
        lines(&plan(&snap, &[]))[0],
        format!("Replaced {TPL}; your previous version is in {TPL}.bak\n")
    );
    // A `.bak` that cannot be read is taken.
    snap.files.insert(bak.clone(), None);
    assert_eq!(
        lines(&plan(&snap, &[]))[0],
        format!("Replaced {TPL}; your previous version is in {TPL}.bak.2\n")
    );
}

// "install treats an invalid manifest as absent"
#[test]
fn an_invalid_manifest_is_read_as_absent_and_a_differing_template_backed_up() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    fs::write(h.join(MANIFEST), "{not json").expect("write");
    assert_eq!(resolve(h).expect("resolve").manifest, None);

    let mut snap = installed();
    snap.manifest = None;
    put(&mut snap, TPL, "# my spec template\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            KEPT_CONFIG.to_string(),
            format!("Replaced {TPL}; your previous version is in {TPL}.bak\n"),
            initialized(),
        ]
    );
    assert_eq!(manifest_of(&steps).get(TPL), Some(&sha256(&shipped(TPL))));
}

// "install over a home without a manifest keeps a differing standard as edited"
#[test]
fn without_a_manifest_a_differing_standard_is_kept_as_edited() {
    let mut snap = fresh();
    put(&mut snap, STD, "# my develop\n");
    let steps = plan(&snap, &[]);
    assert_eq!(
        lines(&steps),
        [
            format!("Kept your edited {STD} (shipped version: {STD_DEFAULT})\n"),
            initialized(),
        ]
    );
    assert_eq!(on(&steps, STD), Vec::<String>::new());
    assert_eq!(on(&steps, STD_DEFAULT), [write_shipped(STD)]);
    assert_eq!(on(&steps, &format!("{STD}.bak")), Vec::<String>::new());
    assert_eq!(manifest_of(&steps).get(STD), Some(&sha256(&shipped(STD))));
}

// "install keeps a user standard with a newly shipped name, on every install while the clash lasts"
#[test]
fn a_user_standard_with_a_newly_shipped_name_is_kept_on_every_install_while_the_clash_lasts() {
    let line = format!(
        "Kept your {STD}: theway now ships a file with that name (its version: {STD_DEFAULT})\n"
    );
    let mut snap = installed();
    unlist(&mut snap, STD);
    put(&mut snap, STD, "# my own develop standard\n");
    for round in 0..2 {
        let steps = plan(&snap, &[]);
        assert_eq!(
            lines(&steps),
            [KEPT_CONFIG.to_string(), line.clone(), initialized()],
            "{round}"
        );
        assert_eq!(on(&steps, STD), Vec::<String>::new());
        assert_eq!(on(&steps, STD_DEFAULT), [write_shipped(STD)]);
        assert_eq!(on(&steps, &format!("{STD}.bak")), Vec::<String>::new());
        assert!(!manifest_of(&steps).contains_key(STD));
        // The next install finds the shipped copy written next to it.
        default_entry(&mut snap, "standards", "develop.default.md", true);
    }
}

// "install records a user standard identical to the newly shipped one, with no line"
#[test]
fn a_user_standard_identical_to_the_newly_shipped_one_is_recorded_with_no_line() {
    let mut snap = installed();
    unlist(&mut snap, STD);
    let steps = plan(&snap, &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, STD), Vec::<String>::new());
    assert_eq!(on(&steps, STD_DEFAULT), ["remove if any"]);
    assert_eq!(manifest_of(&steps).get(STD), Some(&sha256(&shipped(STD))));
}

// "install keeps a folder in standards/ whose name ends in .default.md"
#[test]
fn a_folder_in_standards_whose_name_ends_in_default_md_is_kept() {
    let mut snap = installed();
    default_entry(&mut snap, "standards", "x.default.md", false);
    let steps = plan(&snap, &[]);
    assert_eq!(on(&steps, "standards/x.default.md"), Vec::<String>::new());
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
}

// "install --standards sre,quality turns on exactly those two keys and keeps config.default.yaml shipped"
#[test]
fn a_new_config_yaml_has_the_standards_given_on_and_config_default_yaml_stays_shipped() {
    let keys = ["sre".to_string(), "quality".to_string()];
    let steps = plan(&fresh(), &keys);
    let config = enable_standards(&String::from_utf8_lossy(&shipped("config.yaml")), &keys);
    assert_eq!(on(&steps, "config.yaml"), [format!("write {config}")]);
    assert_eq!(
        on(&steps, "config.default.yaml"),
        [write_shipped("config.yaml")]
    );
    assert_eq!(lines(&steps), [initialized()]);
}

// "install --standards none writes the shipped config with no line"
#[test]
fn no_standards_write_the_shipped_config_with_no_line() {
    let steps = plan(&fresh(), &[]);
    assert_eq!(on(&steps, "config.yaml"), [write_shipped("config.yaml")]);
    assert_eq!(lines(&steps), [initialized()]);
}

// "install with no flag and no terminal writes the shipped config and prints the opt-in line": the opt-in line is
// install's, after init's lines.
#[test]
fn no_flag_writes_the_shipped_config_and_init_prints_only_its_own_line() {
    let steps = plan(&fresh(), &[]);
    assert_eq!(
        steps[..3],
        [
            Step::Op(Op::CreateDir(PathBuf::from(HOME))),
            Step::Op(Op::Write(at("config.default.yaml"), shipped("config.yaml"))),
            Step::Op(Op::Write(at("config.yaml"), shipped("config.yaml"))),
        ]
    );
    assert_eq!(lines(&steps), [initialized()]);
}

// "install over an existing config.yaml prints no opt-in line": init keeps the config.
#[test]
fn a_second_install_keeps_the_config_and_writes_no_shipped_file_again() {
    let steps = plan(&installed(), &[]);
    assert_eq!(lines(&steps), [KEPT_CONFIG.to_string(), initialized()]);
    assert_eq!(on(&steps, "config.yaml"), Vec::<String>::new());
    for rel in shipped_rels() {
        assert_eq!(on(&steps, &rel), Vec::<String>::new(), "{rel}");
    }
    assert_eq!(manifest_of(&steps), full_manifest());
    let writes = touched(&steps);
    assert!(!writes.iter().any(|p| p.to_string_lossy().ends_with(".bak")));
}

#[test]
fn resolve_reads_what_the_plan_decides_on() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    let write = |rel: &str, text: &str| {
        let path = h.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    };
    write("config.yaml", "x");
    write(STD, "# mine\n");
    write(TPL, "# tpl\n");
    write(&format!("{TPL}.bak"), "# bak\n");
    write(&format!("{TPL}.bak.1"), "# bak 1\n");
    write("standards/orphan.default.md", "o");
    fs::create_dir_all(h.join("standards").join("dir.default.md")).expect("mkdir");
    write("standards/gone.md", "# gone\n");
    write("standards/notes.txt", "n");
    let mut manifest = full_manifest();
    manifest.insert("standards/gone.md".to_string(), sha256(b"# gone\n"));
    write(MANIFEST, &serde_json::to_string(&manifest).expect("JSON"));
    write("workflows", "not a folder");

    let snap = resolve(h).expect("resolve");
    assert_eq!(snap.manifest, Some(manifest));
    let file = |rel: &str| snap.files.get(rel).cloned();
    assert_eq!(file("config.yaml"), Some(None));
    assert_eq!(file(STD), Some(Some(b"# mine\n".to_vec())));
    assert_eq!(file(TPL), Some(Some(b"# tpl\n".to_vec())));
    assert_eq!(file(&format!("{TPL}.bak")), Some(Some(b"# bak\n".to_vec())));
    assert_eq!(file(&format!("{TPL}.bak.1")), Some(None));
    assert_eq!(file(&format!("{TPL}.bak.2")), None);
    assert_eq!(file("standards/gone.md"), Some(Some(b"# gone\n".to_vec())));
    assert_eq!(file("standards/notes.txt"), None);
    assert_eq!(file("standards/commits.md"), None);
    assert_eq!(
        snap.defaults.get("standards"),
        Some(&vec![
            ("dir.default.md".to_string(), false),
            ("orphan.default.md".to_string(), true),
        ])
    );
    assert_eq!(snap.defaults.get("workflows"), None);
    assert_eq!(snap.defaults.get("prompts"), None);
}

#[cfg(unix)]
#[test]
fn a_shipped_file_that_cannot_be_read_is_inits_error_with_no_line_and_nothing_written() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path().join("home");
    let file = h.join(STD);
    fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    fs::write(&file, "# mine\n").expect("write");
    // Root reads any file whatever its mode.
    if fs::metadata(&file).expect("stat").uid() == 0 {
        return;
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).expect("chmod");
    let done = init(&h, &[]);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod");
    assert!(done.lines.is_empty());
    let error = done.error.expect("an error");
    assert!(
        error.starts_with(&format!("{}: ", file.display())),
        "{error}"
    );
    assert!(!h.join("config.yaml").exists());
}

#[test]
fn apply_prints_only_the_lines_before_the_write_that_fails_then_its_error() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path();
    fs::write(h.join("file"), "x").expect("write");
    let blocked = h.join("file").join("under");
    let steps = vec![
        Step::Op(Op::Write(h.join("a"), b"A".to_vec())),
        Step::Line("one\n".to_string()),
        Step::Op(Op::CreateDir(blocked.clone())),
        Step::Line("two\n".to_string()),
        Step::Op(Op::Write(h.join("b"), b"B".to_vec())),
    ];
    let done = apply(&steps);
    assert_eq!(done.lines, ["one\n"]);
    let error = done.error.expect("an error");
    assert!(
        error.starts_with(&format!("{}: ", blocked.display())),
        "{error}"
    );
    assert_eq!(fs::read(h.join("a")).expect("read"), b"A");
    assert!(!h.join("b").exists());
}

#[test]
fn init_writes_a_fresh_home_and_says_so() {
    let t = tempfile::tempdir().expect("temp dir");
    let h = t.path().join("home");
    let done = init(&h, &[]);
    assert_eq!(done.error, None);
    assert_eq!(done.lines, [format!("Initialized {}\n", h.display())]);
    for rel in shipped_rels() {
        assert_eq!(
            fs::read(h.join(&rel)).expect("read"),
            shipped(&rel),
            "{rel}"
        );
    }
    assert_eq!(
        fs::read(h.join("config.yaml")).expect("read"),
        shipped("config.yaml")
    );
}
