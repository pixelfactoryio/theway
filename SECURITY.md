# Security Policy

## Supported versions

Only the latest release is supported.

## Threat model

### What install changes

- The plugin goes to `$CLAUDE_CONFIG_DIR/skills/theway` (`~/.claude/skills/theway` when unset) and the binary to `~/.local/bin/theway` (or `$THEWAY_INSTALL_DIR`). Install refuses to replace a program there that is not a theway binary.
- The data home is `~/.theway`, or `THEWAY_HOME`. Install refuses a home that is your home folder, one of its parents or `/`, and a custom home with a glob character or a line break.
- Install creates the data home with its `workflows/` and `prompts/` folders when they are missing. It writes no file there and changes none.
- A pointer file is written for a custom home only, at `$XDG_CONFIG_HOME/theway/home` (`~/.config/theway/home` when unset).
- Two rules are added to `permissions.allow` in `$CLAUDE_CONFIG_DIR/settings.json` (`~/.claude/settings.json` when unset):
  - `Bash(theway:*)`;
  - `Read(~/.theway/**)` for the default home, or `Read(//<absolute path>/**)` for a custom one.

  The settings file keeps its mode, or gets `0600` when new.
- Install cleans up after older versions and earlier homes:
  - when the home changed, it removes the previous home's Read rule;
  - it removes the Node-era copies of theway in the install folder.
- Uninstall removes the plugin, the binary when it is theway's, the pointer, and the rules of `THEWAY_HOME`, of the home the pointer names and of `~/.theway`. It keeps the data home, with your workflows and prompts.

### What the commands may do

- `/theway:workflow`: does what the workflow's prompts say for the run, and uses the Workflow tool, inside what your Claude Code permission rules allow, and nothing more. It never creates or edits a workflow or prompt file, nor initializes a repository, to get around a failed step. Its check locks a ref on its first use, as the `theway workflow` bullet says.
- `theway lock` and `theway unlock`: `theway lock` fetches from `https://github.com/<owner>/<repo>` through your `git`, with your git configuration (credential helper, URL rewrites), your hooks turned off and no terminal prompt. theway handles no token. Both commands write only `<home>/lock.yaml` and under `<home>/cache/`. The cache holds the files of a locked commit, with symlinks written as regular files and no submodule or LFS content. `/theway:workflow` and the dashboard never run them.
- `theway workflow`, the check `/theway:workflow` runs before a run: it locks each ref of the checked workflow that has no entry, and fetches again a locked commit missing from the cache, with the same `git` fetch as `theway lock <owner>/<repo>@<ref>`, writing only `<home>/lock.yaml` and under `<home>/cache/`, without a question. This includes the refs a workflow of another repository uses. It never moves an entry, and prints one warning, with the commit, for each ref it locks or fetches. The dashboard fetches nothing.
- `theway run`: starts `claude -p` in the repository for each step, with your Claude Code settings and credentials, and passes no permission flag: your settings decide what each call may do. It also locks a ref on its first use, as `theway workflow` does, and writes only the `--out` and `--events` files you name. `claude -p` without `--bare` runs the hooks of the repository's `.claude/settings.json` and connects the MCP servers of its `.mcp.json`, even in a folder never trusted, so running `theway run` in a checkout you don't trust runs code that checkout supplies.

### Dashboard

- `theway dashboard` binds `127.0.0.1` only and refuses a request whose `Host` is not its own loopback address and port.
- It takes a write only with its own `Origin` and the token it makes at start and puts in its page.
- It writes only `<home>/workflows/`, `<home>/prompts/`, a project's two same folders, `<home>/history/` and `<home>/dashboard.json`. The workflows and prompts are instructions to every run, as "Untrusted content" says.

### Input checks

- Project keys given with `--project` must match `^[A-Za-z0-9-]{1,200}$`, and a derived key longer than 200 characters is refused.
- A path built from a project key stays inside the data home.

### Releases

- The package is published with npm trusted publishing, from the `npm` environment, by the release workflow, only when release-please creates a release, i.e. when its release PR is merged to `main`.
- It carries a SLSA provenance attestation.
- Every workflow action is pinned to a commit SHA, and a test enforces it.

### Untrusted content

- theway runs inside Claude Code with your permissions, and the text it reads (code, CI logs, PR text, web pages, other agents' output) can contain prompt injection.
- The Authority rule, the text `theway authority` prints, built into the binary, tells the model and every spawned agent to treat that text as data.
- The same rule treats the data home's workflows and prompts as instructions: anyone who can write to the data home can steer every command. Keep it writable only by you. The prompts and the workflow a run uses from another repository, from a locked commit in `<home>/cache/` or from the folder a `<home>/lock.yaml` entry names, are instructions too, written by that repository's owners. Every other file there is data. Naming a ref in a workflow, or giving one to `/theway:workflow`, is enough: the check locks it on its first use without a question, and a workflow of another repository can name refs of a third one.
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
