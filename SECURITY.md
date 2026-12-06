# Security Policy

## Supported versions

Only the latest release is supported.

## Threat model

### What install changes

- The plugin goes to `$CLAUDE_CONFIG_DIR/skills/theway` (`~/.claude/skills/theway` when unset) and the binary to `~/.local/bin/theway` (or `$THEWAY_INSTALL_DIR`). Install refuses to replace a program there that is not a theway binary.
- The data home is `~/.theway`, or `THEWAY_HOME`. Install refuses a home that is your home folder, one of its parents or `/`, and a custom home with a glob character or a line break.
- Install writes into the data home:
  - `config.yaml`, only when absent, and `config.default.yaml`, always;
  - the shipped standards, templates, workflows and prompts: an unedited one is updated, an edited one is kept with the shipped version next to it as `<stem>.default.<ext>`; in `standards/`, `workflows/` and `prompts/`, a file of yours with a shipped name is kept and an unedited file theway stops shipping is removed; in `templates/`, on a first install without a manifest a differing file is backed up to `.bak` before being replaced;
  - the `.shipped.json` manifest.
- A pointer file is written for a custom home only, at `$XDG_CONFIG_HOME/theway/home` (`~/.config/theway/home` when unset).
- Two rules are added to `permissions.allow` in `$CLAUDE_CONFIG_DIR/settings.json` (`~/.claude/settings.json` when unset):
  - `Bash(theway:*)`;
  - `Read(~/.theway/**)` for the default home, or `Read(//<absolute path>/**)` for a custom one.

  The settings file keeps its mode, or gets `0600` when new.
- Install cleans up after older versions and earlier homes:
  - it removes the legacy `Edit(<root>/*/changes/**)` rule and the 0.2.0 rules;
  - when the home changed, it removes the previous home's Read rule;
  - it deletes the 0.2.0 launcher files under `<home>/bin`, only when their contents match what 0.2.0 wrote;
  - it moves the shipped standards of the old `data/standards/` layout to `standards/`, and removes `data/standards/` and then `data/` when empty;
  - it removes the unedited step files and schemas earlier versions shipped in `steps/` and `schemas/`, keeps every other file there with a message, and removes each folder when empty; it never removes a file from a project's `steps/`.
- Uninstall removes the plugin, the binary when it is theway's, the pointer, and the rules of `THEWAY_HOME`, of the home the pointer names and of `~/.theway`, plus the legacy `Edit(<root>/*/changes/**)` rule and the 0.2.0 rules. It keeps the data home, with your changes and config.

### What the commands may do

- `engineering`: writes only the change folder, with throwaway probes in a `mktemp -d` directory.
- `workflow`: does what the workflow's prompts say for the run, and nothing more: edits the repository, in your session or through agents, and ticks the change's tasks with `theway task done` and writes its `notes.md` in its change folder; commits only on the change's feature branch; pushes that branch and opens its PR only when a prompt says to; writes change folders and `mktemp -d` directories; never force-pushes or pushes the default branch; merges only on your explicit yes; pushes, PRs and merges go through the commands `git-host.md` names, never bypassing required reviews or checks; its check locks a ref on its first use, as the `theway workflow` bullet says.
- `archive`: moves a change folder to `changes/archive/<date>-<change-id>/` only when you name the change and say to archive it; with `--force` only when you accept its open tasks.
- `document`: writes and overwrites `docs/architecture/*` in the repository.
- `list`: reads only; runs `theway path`, `theway project` and `theway list`.
- `theway lock` and `theway unlock`: `theway lock` fetches from `https://github.com/<owner>/<repo>` through your `git`, with your git configuration (credential helper, URL rewrites), your hooks turned off and no terminal prompt. theway handles no token. Both commands write only `<home>/lock.yaml` and under `<home>/cache/`. The cache holds the files of a locked commit, with symlinks written as regular files and no submodule or LFS content. `/theway:workflow` and the dashboard never run them.
- `theway workflow`, the check `/theway:workflow` runs before a run: it locks each ref of the checked workflow that has no entry, and fetches again a locked commit missing from the cache, with the same `git` fetch as `theway lock <owner>/<repo>@<ref>`, writing only `<home>/lock.yaml` and under `<home>/cache/`, without a question. This includes the refs a workflow of another repository uses. It never moves an entry, and prints one warning, with the commit, for each ref it locks or fetches. The dashboard fetches nothing.

### Dashboard

- `theway dashboard` binds `127.0.0.1` only and refuses a request whose `Host` is not its own loopback address and port.
- It takes a write only with its own `Origin` and the token it makes at start and puts in its page.
- It writes only `<home>/workflows/`, `<home>/prompts/`, a project's two same folders, `<home>/history/`, and the `change.yaml` and Markdown files of a project's active change folders (`<home>/projects/<key>/changes/<id>/`). Those files are instructions to every command, as "Untrusted content" says.

### Input checks

- Project keys given with `--project` must match `^[A-Za-z0-9-]{1,200}$` (a derived key longer than 200 characters is refused), and change IDs `^[a-z0-9]+(?:-[a-z0-9]+)*$`.
- Both are at most 200 characters.
- A path built from them stays inside the data home.

### Releases

- The package is published with npm trusted publishing, from the `npm` environment, by the release workflow, only when release-please creates a release, i.e. when its release PR is merged to `main`.
- It carries a SLSA provenance attestation.
- Every workflow action is pinned to a commit SHA, and a test enforces it.

### Untrusted content

- theway runs inside Claude Code with your permissions, and the text it reads (code, CI logs, PR text, web pages, other agents' output) can contain prompt injection.
- The Authority rule in `authority.md` tells the model and every spawned agent to treat that text as data.
- The same rule treats the data home's `config.yaml`, standards, templates, prompts, steps and workflows as instructions: anyone who can write to the data home can steer every command. Keep it writable only by you. The prompts and the workflow a run uses from another repository, from a locked commit in `<home>/cache/` or from the folder a `<home>/lock.yaml` entry names, are instructions too, written by that repository's owners. Every other file there is data. Naming a ref in a workflow, or giving one to `--workflow`, is enough: the check locks it on its first use without a question, and a workflow of another repository can name refs of a third one.
- Claude Code loads a repository's own instruction files (CLAUDE.md, CLAUDE.local.md, `.claude/CLAUDE.md`, `.claude/rules/`, AGENTS.md and the files they import) as instructions. Read them before running theway in a repository you don't trust.
- Claude Code's permission settings remain the boundary that actually enforces anything.

### In scope

- The CLI and install/uninstall.
- Command text that grants more than the authority stated above.
- Injected text that makes a command exceed that authority.

Claude Code itself and your own permission settings are out of scope: report those to their owners.

## Reporting a vulnerability

Report vulnerabilities through GitHub private vulnerability reporting: open the Security tab of this repository and click "Report a vulnerability". Never report them in public issues.

Expect a first response within 7 days.
