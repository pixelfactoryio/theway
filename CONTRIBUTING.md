# Contributing

## Ways to contribute

- Report a bug or request a feature with the issue forms.
- Open a pull request. Start larger changes with an issue, so the approach is agreed before you write the code.

## Development setup

Install bun 1.3.14, Rust 1.100.0 (rustup reads it from `cli/rust-toolchain.toml`) and Node.js, which the npm launcher's test runs, then run:

```bash
bun install
bun run typecheck
bun run lint
bun run format:check
bun run test
claude plugin validate plugin --strict
```

`bun run test` builds, then runs the tests. Raw `bun test` needs a prior `bun run build`: many tests load the generated dashboard assets and run the built binary.

## Repo layout

- `cli/`: the theway binary, in Rust. Its [architecture](cli/ARCHITECTURE.md) describes the crate and the rules its modules keep.
- `src/`: the dashboard's client and the modules it shares; the binary embeds the client's build.
- `plugin/`: the Claude Code plugin: the `/theway:workflow` command and the script that runs its agent steps.
- `bin/`: the npm launcher, which runs the release binary of the machine.
- `dist/`: the licences, from `bun run build`. It is not committed.
- `test/`: the tests.

## Testing a local build

```bash
bun run build
THEWAY_HOME=$(mktemp -d) cli/target/release/theway path
```

Point `THEWAY_HOME` at a temporary folder, and never run `install` or `uninstall` of a local build on your own machine: they write to your Claude Code setup.

## Commit and PR conventions

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). Pull requests are squash-merged and the PR title becomes the commit message, so the PR title is checked.

Allowed types: `feat`, `fix`, `docs`, `ci`, `refactor`, `chore`, `test`, `build`, `perf`, `style`, `revert`.

Before 1.0, `feat` bumps the minor version and `fix` bumps the patch version. Mark a breaking change with `!`, for example `feat!: drop support for Node.js 20`.

## Release process

release-please opens a release PR from the commits on `main`. Maintainers merge it to cut the release, and the release workflow publishes the binaries and the install scripts as release assets, the Homebrew formula to the `pixelfactoryio/tools` tap and the npm package.

## Code of conduct and security

- Follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- Report vulnerabilities as described in [SECURITY.md](SECURITY.md), never in a public issue. It also holds the threat model.
