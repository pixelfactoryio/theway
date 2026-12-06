# theway

Claude Code writes code fast, but it follows a process only when you drive it. In every session you ask for the spec, then the review, then the CI fix, and a step you forget does not happen.

With theway, you write that process as a workflow and Claude Code follows it. Every run goes through the same steps in the same order, and a failed step is handled the way you decided.

![A Claude Code session: /theway:engineering writes the spec and tasks, then /theway:develop implements them](.github/demo.gif)

*Real Claude Code session on Sonnet, sped up. Idle waits shortened.*

## Workflows

A workflow is your development process, for Claude Code to follow. It decides which steps there are and in what order, who does each step, what happens when a step fails, and when the run stops and comes back to you.

You run a workflow with `/theway:workflow --workflow <name>`.

## Features

| Feature | What it does |
|---|---|
| [Predictable runs](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/#predictable-runs) | The order of the steps and what follows each result are fixed in the workflow. For the steps done by agents, a script applies them. |
| [Failure handling](https://pixelfactoryio.github.io/theway/docs/concepts/results/#failure-handling) | When a step fails, the fix you named for it runs, then the step runs again, up to its number of tries. With no fix, the run fails. |
| [`blocked`](https://pixelfactoryio.github.io/theway/docs/concepts/results/#results) | A step that needs your decision stops the run with its question. |
| [Session or agents](https://pixelfactoryio.github.io/theway/docs/concepts/steps/#session-or-agents) | A step is done by Claude in your session, or by a separate agent on the model you choose. |
| [Matrix](https://pixelfactoryio.github.io/theway/docs/concepts/steps/#matrix) | One step run several times, once per value in a list you give it. Through agents, the runs go in parallel. |
| [Inputs](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/#inputs) | What you give a workflow when you run it, such as the file to test. |
| [Reports](https://pixelfactoryio.github.io/theway/docs/concepts/results/#reports) | What a step says when it ends. Every later step reads it. |
| [The check before a run](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/#the-check-before-a-run) | theway checks the workflow and every prompt it uses. A workflow with a mistake does not start. |
| [For one project](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/#for-one-project) | A project's own version of a workflow or a prompt replaces the general one. |
| [Workflow editor](https://pixelfactoryio.github.io/theway/docs/dashboard/) | Use it to read and change a workflow as a picture of its steps. Run `theway dashboard` and open the URL it prints. |

## Shipped workflows

theway ships four opinionated workflows. They follow one way of working, which is a spec before the code, reviewed, then implemented and reviewed against that spec. They are ordinary workflows, so you can use them as they are, edit them, or not use them at all.

| Workflow | |
|---|---|
| [`engineering`](https://pixelfactoryio.github.io/theway/docs/examples/full-change/) | Claude writes a spec and its ordered tasks from your request, and two critic agents review them. |
| [`engineering-light`](https://pixelfactoryio.github.io/theway/docs/examples/light-fix/) | The same for a small change with nothing to decide, with a short spec and one critic. |
| [`develop`](https://pixelfactoryio.github.io/theway/docs/examples/full-change/#run) | Claude does the tasks in your session and commits nothing. |
| [`agents`](https://pixelfactoryio.github.io/theway/docs/examples/workflow/) | Agents do the tasks on a branch, review the diff, open the pull request and fix failed checks. |

## Install

### Install script (recommended)

macOS, Linux:

```bash
curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://github.com/pixelfactoryio/theway/releases/latest/download/install.ps1 | iex
```

The script installs the `theway` CLI in `~/.local/bin` and the Claude Code plugin.

### Homebrew

```bash
brew install pixelfactoryio/tools/theway
theway install
```

### npm

```bash
npm install -g @pixelfactoryio/theway
theway install
```

```bash
npx --yes @pixelfactoryio/theway@latest install
```

### Pin to a release

`THEWAY_VERSION=X.Y.Z` for the install scripts, `@X.Y.Z` for npx:

```bash
curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | THEWAY_VERSION=X.Y.Z sh
npx --yes @pixelfactoryio/theway@X.Y.Z install
```

Options, updates and uninstall: [Installation](https://pixelfactoryio.github.io/theway/docs/installation/).

## First run

This first run uses the shipped workflows. In your repository, start Claude Code and describe what you want:

```text
/theway:engineering add rate limiting, 60 requests per minute per IP, /health exempt
```

With the `engineering` workflow, Claude reads the code, then writes a spec and an ordered list of tasks in a new change, here `add-rate-limiting`. It writes no code. Read the spec, then implement it:

```text
/theway:workflow add-rate-limiting
```

With the default `develop` workflow, Claude does the tasks in your session, on the working tree, and commits nothing. To have agents do them on a branch and open a reviewed pull request, run the `agents` workflow instead:

```text
/theway:workflow --workflow agents add-rate-limiting
```

Claude Code asks you to approve each write to the theway home (`~/.theway` by default), because install adds a read rule only. Allow edits with `/permissions`, or use auto mode.

The whole run, with its spec, tasks and report: [The engineering and develop workflows](https://pixelfactoryio.github.io/theway/docs/examples/full-change/).

## Documentation

[pixelfactoryio.github.io/theway](https://pixelfactoryio.github.io/theway/)

## Requirements

- macOS, Linux or Windows, on x86_64 or arm64; Linux needs glibc 2.17 or later, or musl
- Claude Code
- Node.js, for the npm channel only
- git
- the GitHub CLI (`gh`), for the `agents` workflow only

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). The licences of the third-party code theway ships are in THIRD-PARTY-NOTICES.txt, a release asset of each release and in the npm package at dist/licenses/THIRD-PARTY-NOTICES.txt.
