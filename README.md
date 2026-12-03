# theway

theway is a Claude Code plugin for workflows: YAML lists of steps, each a Markdown prompt that answers pass or fail; a failed step runs its fix prompt, then runs again. The shipped workflows write a spec, then implement it.

Each step runs in your session or through agents, on the model it names, and its report goes to the steps after it. Workflows and prompts can be edited or added for every project or for one. See [Workflows](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/).

The shipped workflows are spec-first: `/theway:engineering` writes a spec and an ordered task list, and `/theway:workflow` implements it, in your session (`develop`) or through agents that open a reviewed, CI-green pull request (`agents`).

![A Claude Code session: /theway:engineering writes the spec and tasks, then /theway:develop implements them](.github/demo.gif)

*Real Claude Code session on Sonnet, sped up. Idle waits shortened.*

`theway dashboard` serves a local web view of your changes, workflows and prompts at `http://127.0.0.1:4870/`: a single page built into the CLI, reachable from this machine only, that reads the theway home as it is on every request.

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

## Documentation

[pixelfactoryio.github.io/theway](https://pixelfactoryio.github.io/theway/)

## Requirements

- macOS, Linux (x86_64, arm64) or Windows (x64, arm64)
- Claude Code
- Node.js, for the npm channel only

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). The licences of the third-party code theway ships are in THIRD-PARTY-NOTICES.txt, a release asset of each release and in the npm package at dist/licenses/THIRD-PARTY-NOTICES.txt.
