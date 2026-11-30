# theway

theway is a Claude Code plugin for workflows: YAML lists of steps, each a Markdown prompt that answers pass or fail; a failed step runs its fix prompt, then runs again. The shipped workflows write a spec, then implement it.

Each step runs in your session or through agents, on the model it names, and its report goes to the steps after it. Workflows and prompts can be edited or added for every project or for one. See [Workflows](https://pixelfactoryio.github.io/theway/docs/concepts/workflows/).

The shipped workflows are spec-first: `/theway:engineering` writes a spec and an ordered task list, and `/theway:workflow` implements it, in your session (`develop`) or through agents that open a reviewed, CI-green pull request (`agents`).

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
