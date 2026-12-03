---
description: List the active and archived changes of the current project
author: Amine
allowed-tools: Bash(theway:*)
---

# theway: List Changes

## Locate the home

Run `theway path` and use the folder it prints as `<home>`, never a path from elsewhere: theway files of the current project are stored in `<home>/projects/<key>/`: run `theway project` for its key and folder; never compute the key yourself.

- If `theway` is not found, tell the user to add the folder theway is installed in (`~/.local/bin` by default) to their `PATH`, or to run `npx --yes @pixelfactoryio/theway@latest install` then `/reload-plugins`, and stop.
- If any `theway` subcommand fails with `error: unknown command '<name>'`, the installed `theway` is older than these commands: tell the user to update it the way it was installed, `brew upgrade theway` then `theway install` (Homebrew), `npm install -g @pixelfactoryio/theway@latest` then `theway install` (global npm install), run the install script again, `curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | sh` (macOS, Linux) or `irm https://github.com/pixelfactoryio/theway/releases/latest/download/install.ps1 | iex` (Windows), or `npx --yes @pixelfactoryio/theway@latest install` (npx), then `/reload-plugins`, and stop.
- If a `theway` subcommand exits 1 otherwise, quote the error line it wrote to stderr and stop, unless the step that runs it says what to do instead. The steps that do are `validate-id` (fix the ID), `next-id` (fix the series ID) and `archive` (open tasks or an invalid `change.yaml`: show the lines it printed; `--force` only on the user's explicit acceptance).
- Quote every `theway: warning:` line in your report.
- Do not check for files under `<home>` before reading them. If a file under `<home>/standards/` or `<home>/templates/` does not exist, theway is not set up: tell the user to run `theway install` then `/reload-plugins` and stop.

## List

Run:

```bash
theway list
```

Show the output to the user as-is. For each change shown as `invalid: …`, run `theway change <change-id>` and show the error lines it prints; do not edit its `change.yaml` unless the user asks.
