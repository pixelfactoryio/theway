# theway

theway runs the workflows you write in Claude Code: YAML steps, each a Markdown prompt that passes or fails, with a fix and a retry on failure. Spec-first workflows ship as defaults.

A workflow is a YAML file listing steps. Each step uses a Markdown prompt, runs in your session or through agents, and answers pass, fail or blocked; a fail runs the step's fix, when it has one, then the step again. Every change goes through the same steps, and you can rewrite any of them, for every project or for one. See [Workflows](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/).

The shipped workflows are spec-first: `/theway:engineering` writes a spec and an ordered task list, and `/theway:workflow` implements it, in your session (`develop`) or through agents that open a reviewed, CI-green pull request (`agents`). Use them as they are, or replace them.

![A Claude Code session: /theway:engineering writes the spec and tasks, then /theway:develop implements them](.github/demo.gif)

*Real Claude Code session on Sonnet, sped up. Idle waits shortened.*

`theway dashboard` serves a local web view of your changes, workflows and prompts at `http://127.0.0.1:4870/`: a single page built into the CLI, reachable from this machine only, that reads the theway home as it is on every request.

## Install

```bash
npx --yes @pixelfactoryio/theway@latest install
```

Pin to a release:

```bash
npx --yes @pixelfactoryio/theway@X.Y.Z install
```

## Documentation

[pixelfactoryio.github.io/theway](https://pixelfactoryio.github.io/theway/)

## Requirements

- Node.js 22.13 or later
- macOS, Linux or Windows
- Claude Code

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). The npm package ships the licences of the third-party code it bundles in dist/licenses/THIRD-PARTY-NOTICES.txt.
