# The rules of a run, as cases

This folder holds the rules of a run as cases: which step comes next, what follows `pass`, `fail` and `blocked`, the fix and its tries, and the text each agent gets. Each case is checked against `plugin/workflows/theway-agents.js` in this repository, and by programs that run workflows themselves.

## A case

Each file of `cases/` is one case, a JSON object with these keys:

- `context`: `repo`, `home` and `projectDir`, the folders of the run.
- `workflow`: a resolved document as `theway workflow --compact` prints it.
- `script`: for each call label, the list of answers in call order. An answer is `{"result", "report"}`, `null` (the call gives no result) or `{"throw": "<message>"}` (the call fails).
- `expected`: `status`, `error`, `reports` (each `label`, `round`, `result`, `report`) and `calls` (each `label`, `step`, `model` or `null`, `prompt`), in the order the script makes them. A call's `step` is the name of the step it belongs to: the label of the step's first run without a trailing `[…]`. An `on_fail` call belongs to its step. In a `prompt`, `<authority>` stands for the authority text with trailing whitespace removed.

## Running a case

Give the script, or the program, the case's `workflow`, its `context`, every step of the workflow, `reports` starting as `[]`, and as authority text the stdout of `theway authority` of the same binary.

Answer each call from `script` by its label, in order: `null` is a call with no result, and `throw` is a call that fails with that message.

## What must match

- `status`, `error` and `reports` of the outcome.
- Each call's `label`, `step`, `model` and `prompt`, in order, with `<authority>` replaced by the authority text without trailing whitespace.

## The rules version

`rules.json` holds `version`, the version of the rules, and `digest`, the lowercase hex SHA-256 of this byte sequence: for each file of `cases/` in ascending order of file name (code unit order), the file name, one line feed, then the file's bytes.

`theway workflow` prints `version` as `rules`. A program that runs workflows from that document refuses a `rules` it has not passed.

When a case is added, removed or changed, `version` is raised by one, in `rules.json` and in the binary, and `digest` is set again.
