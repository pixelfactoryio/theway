# theway

Claude Code writes code fast, but it follows a process only when you drive it. In every session you ask for the spec, then the review, then the CI fix, and a step you forget does not happen.

With theway, you write that process as a workflow and Claude Code follows it. Every run goes through the same steps in the same order, and a failed step is handled the way you decided.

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

## Spec-driven workflows

[pixelfactoryio/theway-workflows](https://github.com/pixelfactoryio/theway-workflows) holds workflows for one way of working: a spec and its tasks first, reviewed, then implemented and reviewed against that spec. They run by ref, like any workflow of [another repository](https://pixelfactoryio.github.io/theway/docs/concepts/repositories/).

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

In a repository, start Claude Code and run a workflow of another repository. It changes no file and reports `Hello, world!`.

```text
/theway:workflow --workflow pixelfactoryio/theway-hello-world/workflows/hello.yaml@v1
```

To write a workflow for your own process, see [A workflow of your own](https://pixelfactoryio.github.io/theway/docs/examples/own-workflow/).

## Documentation

[pixelfactoryio.github.io/theway](https://pixelfactoryio.github.io/theway/)

## Requirements

- macOS, Linux or Windows, on x86_64 or arm64; Linux needs glibc 2.17 or later, or musl
- Claude Code
- Node.js, for the npm channel only
- git

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). The licences of the third-party code theway ships are in THIRD-PARTY-NOTICES.txt, a release asset of each release and in the npm package at dist/licenses/THIRD-PARTY-NOTICES.txt.
