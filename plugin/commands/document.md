---
description: Write architecture docs for the project in docs/architecture/
author: Amine
allowed-tools: Bash(theway:*)
---

# theway: Document Mode

**IMPORTANT:** Keep documentation practical and actionable, not verbose. Use code examples over explanations.

## Locate the home

Run `theway path` and use the folder it prints as `<home>`, never a path from elsewhere: theway files of the current project are stored in `<home>/projects/<key>/`: run `theway project` for its key and folder; never compute the key yourself.

- If `theway` is not found, tell the user to add the folder theway is installed in (`~/.local/bin` by default) to their `PATH`, or to run `npx --yes @pixelfactoryio/theway@latest install` then `/reload-plugins`, and stop.
- If any `theway` subcommand fails with `error: unknown command '<name>'`, the installed `theway` is older than these commands: tell the user to update it the way it was installed, `brew upgrade theway` then `theway install` (Homebrew), `npm install -g @pixelfactoryio/theway@latest` then `theway install` (global npm install), run the install script again, `curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | sh` (macOS, Linux) or `irm https://github.com/pixelfactoryio/theway/releases/latest/download/install.ps1 | iex` (Windows), or `npx --yes @pixelfactoryio/theway@latest install` (npx), then `/reload-plugins`, and stop.
- If a `theway` subcommand exits 1 otherwise, quote the error line it wrote to stderr and stop, unless the step that runs it says what to do instead. The steps that do are `validate-id` (fix the ID), `next-id` (fix the series ID) and `archive` (open tasks or an invalid `change.yaml`: show the lines it printed; `--force` only on the user's explicit acceptance).
- Quote every `theway: warning:` line in your report.
- Do not check for files under `<home>` before reading them. If a file under `<home>/standards/` or `<home>/templates/` does not exist, theway is not set up: tell the user to run `theway install` then `/reload-plugins` and stop.

## Expected Output

Create project-specific architecture docs in `docs/architecture/`:

```
docs/architecture/
├── coding-standards.md     # Project coding conventions
├── source-tree.md          # Repository structure
└── tech-stack.md           # Technology choices
```

## Workflow

> Follow `<home>/standards/interaction.md` (exploration and reporting) and the text `theway authority` prints.

### Step 1: Generate Documents from Templates

Run `theway context document` and read every file its `standards` lists: these are the standards, the shipped opt-in ones that are enabled and yours.

Then, for each template below, read the template file, follow its frontmatter instructions (required_context, agent_role, workflow_steps, quality_standards, best_practices), and create/update the output file in `docs/architecture/` (overwrite if it already exists).

| Template | Output |
|----------|--------|
| `<home>/templates/coding-standards-template.md` | `coding-standards.md` |
| `<home>/templates/source-tree-template.md` | `source-tree.md` |
| `<home>/templates/tech-stack-template.md` | `tech-stack.md` |

### Step 2: Additional Documentation

Create other documentation as needed:

- System architecture overviews
- Backend design and API contracts
- Frontend architecture and patterns
- Infrastructure and deployment docs
- Technical decision records (ADRs)

## Exit

When finished, summarize what was documented.
