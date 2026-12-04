# theway

Claude Code writes code fast, but it follows a process only when you drive it. In every session you ask for the spec, then the review, then the CI fix, and a step you forget does not happen.

theway is a Claude Code plugin. With it, you write that process once, as a workflow. Claude Code runs every step of it on each change, and stops when a decision is yours.

From a one-line request, Claude makes its decisions while it codes, and you discover them in the diff. The workflows that ship with theway put those decisions in a spec first. With `/theway:engineering`, Claude writes the spec and an ordered list of tasks, and two critic agents review them before you read the spec. With `/theway:workflow`, Claude implements the tasks in your session. With `/theway:workflow --workflow agents`, agents implement them on a branch, review the diff, open the pull request and fix the failed checks.

The spec and its tasks are a change. theway keeps changes, workflows, prompts and standards in the theway home, `~/.theway` by default, outside your repository. To change the shipped workflows or write your own, see [Workflows](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/).

![A Claude Code session: /theway:engineering writes the spec and tasks, then /theway:develop implements them](.github/demo.gif)

*Real Claude Code session on Sonnet, sped up. Idle waits shortened.*

Because these files are outside your repositories, `theway dashboard` serves a local page at `http://127.0.0.1:4870/` with the open changes of every project, and you edit a change, a workflow or a prompt there.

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

Pin to a release: `THEWAY_VERSION=X.Y.Z` for the install scripts, `@X.Y.Z` for npx:

```bash
curl -fsSL https://github.com/pixelfactoryio/theway/releases/latest/download/install.sh | THEWAY_VERSION=X.Y.Z sh
npx --yes @pixelfactoryio/theway@X.Y.Z install
```

Options, updates and uninstall: [Installation](https://pixelfactoryio.github.io/theway/docs/installation/).

## First change

In your repository, start Claude Code and describe the change:

```text
/theway:engineering add rate limiting, 60 requests per minute per IP, /health exempt
```

Claude reads the code, then writes a spec and an ordered list of tasks in a new change, here `add-rate-limiting`. It writes no code. Read the spec, then implement it:

```text
/theway:workflow add-rate-limiting
```

Claude does the tasks in your session, on the working tree, and commits nothing. To have agents do them on a branch and open a reviewed pull request, run this command instead:

```text
/theway:workflow --workflow agents add-rate-limiting
```

Claude Code asks you to approve each write to the theway home, because install adds a read rule only. Allow edits with `/permissions`, or use auto mode.

The whole run, with its spec, tasks and report: [Full change](https://pixelfactoryio.github.io/theway/docs/examples/full-change/).

## Documentation

[pixelfactoryio.github.io/theway](https://pixelfactoryio.github.io/theway/)

## Requirements

- macOS, Linux (x86_64, arm64) or Windows (x64, arm64)
- Claude Code
- Node.js, for the npm channel only
- git
- the GitHub CLI (`gh`), for the `agents` workflow only

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). The licences of the third-party code theway ships are in THIRD-PARTY-NOTICES.txt, a release asset of each release and in the npm package at dist/licenses/THIRD-PARTY-NOTICES.txt.
