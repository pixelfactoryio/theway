# Architecture

This document describes the `theway` binary: how its crate is laid out and the rules every module keeps. Read it before changing the crate. Each module's invariants say what it must never do; the lints at the end enforce the ones a compiler can check.

## Bird's-eye view

`theway` is one binary built from one crate. It has two faces:

- **The commands.** Each `theway <command>` reads the data home (the `THEWAY_HOME`, the pointer or `~/.theway`), the project of the current directory and the workflow and prompt files, prints its result on stdout and its warnings and errors on stderr, and exits. Most commands only read; `install`, `uninstall`, `lock`, `unlock`, `workflow` (a ref on its first use), `run` (its `--out` and `--events` files, and a ref on its first use) and the first run in a project (its key claim) write.
- **The dashboard.** `theway dashboard` serves a local HTTP app on `127.0.0.1`: a single page built into the binary, a read API over the home, a stream that tells the open pages when files under the home change, and the write routes of workflow and prompt files.

The plugin files that install copies into Claude Code are embedded in the binary, so one file is the whole install.

## Entry points

- `main.rs` calls `cli::run`, the crate's only export. `run` parses the command line with clap, resolves the environment once (`io::Env::resolve`) for the commands that need it, checks the installed plugin's version against its own before every command except install and uninstall, runs the command, and turns its `CliError` into stderr lines and the exit code, and the status of `theway run` into the exit code 0, 1 or 2.
- Each command is a `cmd_<name>` function in its own module (`commands::path::cmd_path`, `commands::workflow::cmd_workflow`, `install::cmd_install`, …). It prints its results, warnings and errors through `output`. Three other places print, also through `output`: `cli::run` (the version, an unknown command's lines, a command's error and the plugin-version warning), `dashboard::run` (its warnings and the dashboard's URL) and `dashboard::write::read_settings` (a warning when `dashboard.json` is not valid settings).
- `dashboard::run` starts the server. Its routes are declared in one place, `dashboard::server::routes`: the page and its assets, `/api/projects` for the projects, `/api/workflows` and `/api/prompts` with each file's routes, `/api/check`, `/api/workflows/edit`, `/api/new-file-text`, `/api/dashboard` and `/api/events`.

## Code map

### `cli`

The command line: every command and its arguments as clap types, and `run`, which parses, resolves `Env`, warns when the installed plugin is another version, runs the command and prints its error.

**Architecture Invariant:** the only module that uses clap and the only one that maps an error, or a run's status, to an exit code (1 for an error and a failed run, 2 for a blocked run). It never prints except through `output`, apart from clap's own help and error text (`e.print()`).

### `error`

`CliError`, the one error a command returns, and the lines it prints as. `PathError` converts into it.

**Architecture Invariant:** a command's error is printed once, by `cli::run` through `output::error`.

### `output`

The only writer to stdout and stderr: `print`, `warning`, `info`, `detail`, `error`, and `interactive`, the terminal probe of stdin, stdout and stderr.

**Architecture Invariant:** no other module calls `std::io::stdout`, `std::io::stderr` or a print macro. A closed stream is ignored.

### `io`

The data home and the environment a command runs in (`Env`), path helpers (`normalize`, `resolve_path`), the read helpers, a file's version (`sha256`), and the write helpers every other module writes through (`write_atomic`, `write_bytes`, `create_dir_all`, `rename`, `remove_file`, …).

**Architecture Invariant:** the only module that writes the filesystem, `Appender` included, the file `theway run` appends its events to. `Env::resolve` is the only reader of the process environment, the current directory and the user's home folder for the commands; its readers (`home_dir`, `pointer_path`, `read_pointer`, `theway_home`) are private.

### `ids`

Every ID grammar and the identifiers parsed once at a boundary: `ProjectKey`, `WorkflowName`, `PromptName`, `StepFileName` with its `Kind`, and the CLI parse helpers.

**Architecture Invariant:** the grammar functions are private, so an identifier is built only by parsing; past the boundary, functions take the newtypes, not strings.

### `project`

The project of the current directory: its root (through `git rev-parse`), its key, its folder under the home, and the claim of that key; and the project keys of a home (`project_keys`).

**Architecture Invariant:** the key claim is the one write of project resolution; it starts only `git`. `checkout_root` gives the top level of the current checkout, the repository of `theway run`.

### `assets`

The plugin files embedded in the binary, read through `plugin_files`.

**Architecture Invariant:** the only module that names the embedded plugin; the dashboard's own page bundle is embedded by `dashboard::server`.

### `text`

Text helpers: escaping, the non-empty string check of a YAML value, a prompt's header and a path's segments.

**Architecture Invariant:** reads no file, stream or environment.

### `yaml`

The YAML text helpers: `yaml::text` parses and writes YAML text, `yaml::splice` moves and removes block-list items as lines.

**Architecture Invariant:** works on text only: reads no file, stream or environment.

#### `yaml::text`

YAML text: one parse gives the spanned node tree, the value with aliases resolved and the error with its line; and the YAML text of a value.

**Architecture Invariant:** the only saphyr parser in the crate; reads no file, stream or environment.

#### `yaml::splice`

Moving and removing the items of a block list as lines of text, so comments and blank lines keep their place.

**Architecture Invariant:** works on text only.

### `commands`

The single-file command modules: `lock`, `path`, `unlock` and `workflow`, one `theway <command>` each.

**Architecture Invariant:** a command prints only through `output`.

#### `commands::lock`

`theway lock`: each ref locked to a commit and its commit written into the cache, or with `--path` to a local folder, a locked commit the cache lost restored, an entry moved only with `--update` (with the file list of the move), or the entries listed.

**Architecture Invariant:** writes only `<home>/lock.yaml` and under `<home>/cache/`, through `lock`; every form but the bare listing holds the `lock::guard` lock from before it reads `lock.yaml` until it returns; `lock.yaml` is written after each ref that changed it, never before the ref's cache folder is in place.

#### `commands::unlock`

`theway unlock`: every argument checked against the grammar and the lock first, then each entry removed and the cache folder no remaining entry names.

**Architecture Invariant:** runs no process; writes only `<home>/lock.yaml` and under `<home>/cache/`, holding the `lock::guard` lock from before it reads `lock.yaml` until it returns.

#### `commands::path`

`theway path`: the data home, with a warning when `THEWAY_HOME` and the pointer `Env` captured disagree.

**Architecture Invariant:** reads only, and reads the pointer only from `Env`.

#### `commands::workflow`

`theway workflow <name>`: the workflow it names, checked and resolved, as JSON. Each ref the check found not locked is locked on this first use, and each locked commit the cache lost is fetched again, through `lock::plain`; the workflow is then resolved again, until no ref is left to lock. `resolve_named` is that resolution, which `run` shares.

**Architecture Invariant:** writes only `<home>/lock.yaml` and under `<home>/cache/`, through `lock`, and only for a ref on its first use or a locked commit the cache lost; each round of locking holds the `lock::guard` lock from before it reads `lock.yaml` until its refs are done, and releases it before the workflow is resolved again. A workflow by ref resolves no project key: it runs no `git rev-parse` and writes nothing under `<home>/projects/`.

### `run`

`theway run <name>`: the workflow resolved through `commands::workflow::resolve_named`, the project key resolved for a workflow by ref too; the context of the run (the top level of the checkout from `project::checkout_root`, the home, the project folder, the Authority text); the steps of the run (`Steps`, built from the resolved workflow and read from the compact document's field names); and `cmd_run`, which drives `run::flow`, builds each prompt with `run::prompt`, runs the calls of a batch on scoped `std::thread` threads, at most `--concurrency` at a time, measures each call's duration, prints the progress through `output`, appends the events through `io::Appender` or `output::print`, and writes `--out` through `io::write_atomic`.

**Architecture Invariant:** `cmd_run` is the one command that does not return `Result<(), CliError>`: it returns the run's status to `cli::run`. Its writes are the `--out` file, written once when the run ends, and the `--events` file, created before the first call; neither is written when the command stops before it. It uses no tokio.

#### `run::flow`

The control flow of a run as a state machine, the rules of `theway-agents.js`: the next batch (every run of one step, or its on-fail), the outcomes of a batch in its order, the reports in the order applied, and the end with its status and error.

**Architecture Invariant:** no I/O: it starts no thread or process and reads no file, clock, environment or stream. For a step it reads only the labels of its runs, the label of its on-fail and `tries`, never `runs_on`.

#### `run::prompt`

The prompt of a call: the text `theway-agents.js` gives for the compact document. The fixtures of `test/fixtures/run/` check both sides give the same text.

**Architecture Invariant:** no I/O.

#### `run::harness`

The `Harness` trait, a call (the prompt, the model, the working directory), its outcome (a result with its report, no result, or a throw with its reason) and the session ID and cost a harness gives.

**Architecture Invariant:** no I/O.

#### `run::claude`

The Claude Code harness: one call is one `claude -p --output-format json --json-schema <schema> [--model <model>]` process in the repository, the prompt on stdin, stdout and stderr read while it is written, the environment inherited, no timeout; and the outcome table over its exit code, stdout and stderr.

**Architecture Invariant:** the only module that starts `claude`, and it starts nothing else; it passes no other argument.

#### `run::record`

The run document `--out` writes and the event lines `--events` writes, as serde types whose keys come in a fixed order.

**Architecture Invariant:** no I/O.

### `authority`

`theway authority`: the Authority rule agents quote, a constant of the module.

**Architecture Invariant:** reads nothing: no file, no home, no environment.

### `step_files`

Where the named workflow and prompt files are looked for, global and per project, and which names a folder holds.

**Architecture Invariant:** reads only.

### `language`

The workflow language: a workflow file and the prompts it names, checked and resolved, with every error collected in file order.

**Architecture Invariant:** reads files through `io` (or the overlay the dashboard passes) and never writes.

#### `language::schema`

The `theway.workflow/v1beta1` vocabulary, the rules every reader of a workflow file shares, and the resolved-document types.

**Architecture Invariant:** no I/O.

#### `language::prompt`

A prompt file: its header, its declared inputs and its body, parsed by `parse_prompt_file`.

#### `language::step`

One step of a workflow file checked by `check_step`: its prompt, its `with` inputs, its matrix, its runs and its `on-fail`. `FirstUse` collects the refs a check found not locked, for its caller to lock, and holds the error lines of the locks that failed.

#### `language::resolve`

`resolve_workflow_file`: a workflow file and its steps resolved into the document, or `WorkflowError` with every error line in file order.

#### `language::document`

The resolved workflow document, its steps, runs and inputs, and its compact JSON form.

#### `language::files`

The workflow and prompt files of the home and of a project by `Scope`, their names and their listed items.

### `lock`

The lock of remote repositories: the `<owner>/<repo>@<ref>` grammar, `<home>/lock.yaml`, the cache of locked commits under `<home>/cache/`, the `git` processes that fill it, and the file lock on `<home>/cache/.lock` that every command changing them holds. The grammar and the reading of the lock are what the workflow language calls.

**Architecture Invariant:** writes through `io` only; with `project` and `run::claude`, one of the three modules that start a process, and it starts only `git`.

#### `lock::refs`

The `<owner>/<repo>@<ref>` grammar: `RepoRef`, built only by `parse` or `from_parts`, its key, its GitHub URL, and the comparison of owner and repository ignoring ASCII case.

**Architecture Invariant:** no I/O.

#### `lock::file`

`<home>/lock.yaml`: `check_lock` gives the lock or every error line, `read_lock` reads it (no file is an empty lock), `write_lock` writes it whole with its entries sorted by key; and `Lock::names_commit`, the still-used check of a cache folder.

**Architecture Invariant:** `check_lock` does no I/O, and refuses an entry whose ref is a full commit SHA and whose `sha` is another commit; the file is written whole, through `io::write_atomic`, by `write_lock`, which takes a `HomeLock`.

#### `lock::cache`

The cache folders `<home>/cache/<owner>/<repo>/<sha>/`, `<owner>` and `<repo>` in ASCII lower case: whether a commit is in the cache, the removal of a folder with its emptied parents, the sweep of the `.tmp-` folders an interrupted process left, and the file-by-file comparison of two commits.

**Architecture Invariant:** a commit's folder is whole or gone: it is never changed once written, and is moved to a `.tmp-` name with one rename before it is deleted; `remove_commit` takes a `HomeLock`, and the sweep runs only while a `HomeLock` holds a lock.

#### `lock::fetch`

`Scratch`, the `.tmp-` folder under `<home>/cache` where the `git` processes of one ref run, made by `Scratch::new`, which takes a `HomeLock` and first sweeps the `.tmp-` folders left behind, and removed when dropped: `resolve` (one `git ls-remote`, a tag over a branch) and `write_commit` (a fetch of one commit by SHA into a bare repository, a checkout into a folder without `.git`, one rename into place).

**Architecture Invariant:** every `git` process gets stdin null, `GIT_TERMINAL_PROMPT=0`, `GIT_LFS_SKIP_SMUDGE=1`, `submodule.recurse=false` and an empty `core.hooksPath`; no shell, no other program, no timeout.

#### `lock::guard`

`HomeLock`, the exclusive file lock on `<home>/cache/.lock`, released when dropped: `try_lock` first; when another process holds it, one warning to the caller's sink, then a blocking `lock`. On a file system with no locking, and on Linux when the home is on NFS (`statfs`), no lock is taken and the command goes on.

**Architecture Invariant:** the only caller of `File::try_lock` and `File::lock`, on the file `io::open_lock_file` opens; writes to no stream itself: its one warning goes to the caller's sink. `write_lock`, `Scratch::new` and `remove_commit` take a `HomeLock`, so nothing fetches, writes `lock.yaml` or removes a commit folder without it; the dashboard calls none of them.

#### `lock::plain`

`lock_plain`, one ref locked with no option, as `theway lock <owner>/<repo>@<ref>` and the first use of a ref by `theway workflow` do: a ref with no entry is locked to the commit it names, and a locked commit the cache lost is fetched again.

**Architecture Invariant:** never moves an entry to another commit; the lock file is written only for a new entry, after its commit is in the cache.

### `install`

`theway install` and `theway uninstall`: the plugin in the Claude home, the data home with its empty `workflows/` and `prompts/` folders, the permission rules of `settings.json`, the home pointer and the binary in the install dir. `InstallEnv::resolve` reads every outside input once, `plan` and `uninstall_plan` decide, `apply` and `uninstall_apply` write. Install resolves its channel, what put the running binary on the machine (Standalone, Npx, Npm, Homebrew): under Homebrew and Npm it neither copies the binary nor runs the PATH checks, and uninstall keeps the package manager's binary.

**Architecture Invariant:** `InstallEnv::resolve` is the only other reader of the process environment; the plans never write, prompt or print; only `cmd_install` prompts, through `ask_home` (cliclack); install writes no file in the data home and never renames or removes one there, and only `cmd_install` and `cmd_uninstall` print.

#### `install::env`

`InstallEnv`, every outside input install and uninstall read, resolved once: the user's home, the data home, the Claude home, the channel, the install dir, `PATH` and the running binary.

#### `install::plan`

The install `Plan`, decided from `InstallEnv` and the `Request`: whether to ask for the data home (the default home is not a folder), the chosen data home, the refusals, the write targets and the settings to write.

#### `install::apply`

The writes of install in their order (the binary, the Node-era removals, the plugin, the data home's folders, the pointer, the settings), and the lines and warnings it prints once they are done.

#### `install::uninstall`

The uninstall plan, its removals and its line.

#### `install::settings`

The permission rules for a data home, and the `settings.json` read, its refusals and its write.

#### `install::files`

The files install writes: the plugin folder, the binary in the install dir with the Windows aside copy, and the home pointer.

#### `install::on_path`

The `PATH` check after install: the theway copies on `PATH`, the hint to add the install dir and the warning when another copy comes first.

#### `install::disk`

The disk helpers install and uninstall share: write and run access, folder walks, recursive removal and path identities.

### `dashboard`

`theway dashboard`: the start project, the current-thread tokio runtime, the server's start and graceful stop, and the watch of the home: the server watches the home for as long as it runs and pushes a `changed` event to every open page through `/api/events` after each batch of file events. When the watch cannot start, it warns and serves without it.

**Architecture Invariant:** no module but `lib` and `cli` depends on it; it is the only module that uses tokio, and its runtime is current-thread.

#### `dashboard::server`

The axum app: the routes, the Content-Security-Policy with a style nonce, the Host and Origin guards, the write token, the body limit, the error log, and the embedded page bundle and fonts. Its submodules: `respond` (the JSON responses), `guards` (the request layers), `page` (the page and its embedded assets) and `api` (the route handlers).

**Architecture Invariant:** the only dashboard module, with its submodules, that declares a route or a guard.

#### `dashboard::watch`

The watch of the home: a recursive OS watcher (`notify`) through a 200 ms debouncer, which sends `()` on the server's broadcast channel after each batch of file events, each rescan and each watcher error. A batch whose every path is under `<home>/cache` sends nothing; the home is canonicalized once, when the watch starts, and an event path is compared with `cache` under both the home as given and its canonical path. It returns its start error instead of printing it.

**Architecture Invariant:** never opens or parses a file, and never prints; it only says that something under the home changed.

#### `dashboard::context`

`Ctx`, what every route takes: the data home, the user's home folder taken at start, and the write lock; `Answer`, a route's status and JSON body; and `tilde`, a path under the user's home shown as `~`.

**Architecture Invariant:** `listed_project` is where a route's project parameter is parsed and checked against the home's project keys (`project::project_keys`); no route uses a key it did not list.

#### `dashboard::requests`

What the routes read from a request: the JSON bodies, decoded with serde, and the path parameters of the file routes.

**Architecture Invariant:** decodes and validates only: it reads no file. A body that is not its route's shape is refused `400 invalid body`.

#### `dashboard::projects`

The projects of a home as the sidebar lists them.

**Architecture Invariant:** reads only.

#### `dashboard::files`

The workflow and prompt files as the dashboard reads them, the check of a draft and a workflow's edit. Its submodules: `workflows` (the workflows list and a workflow's check lines), `prompts` (the prompts list, their uses and a prompt's check lines) and `file` (one file's read, check and edit).

**Architecture Invariant:** reads only; every name comes from a listed project and a parsed file name.

#### `dashboard::write`

The dashboard's writes: workflow and prompt files with their history versions, and the sidebar's settings.

**Architecture Invariant:** every path is built from listed or parsed names, never from the request; a workflow or prompt save or restore holds the home's write lock from its base check to its write.

#### `dashboard::find_prompt`

The prompts list as a workflow's view and edits read it, and finding a prompt in a workflow's context.

**Architecture Invariant:** no I/O.

#### `dashboard::new_file_text`

The text a new empty workflow or prompt starts with.

**Architecture Invariant:** no I/O.

#### `dashboard::workflow`

A workflow's text as its page reads and edits it: `draw` (the cards), `form` (the panels), `view` (the page) and `edit` (yaml-edit edits that keep every other byte). `edit` is split into `node` (the YAML node helpers), `with` (the `with` maps), `steps`, `matrix`, `on_fail` and `inputs` (the edits of each).

**Architecture Invariant:** no I/O; every edited text is parsed again, and one that does not parse gives the input text back.

## Cross-cutting concerns

### Errors

A command returns `Result<(), CliError>`, except `cmd_run`, which returns the run's status. Helpers return their results, warnings and errors, or pass warnings to a sink the caller gives them; apart from the printing places listed under Entry points, they never print, and no function exits. `cli::run` prints the error once, through `output::error`, and returns the exit code. No non-test code calls `process::exit`, `panic!`, `todo!`, `unimplemented!` or `.unwrap()`.

### Output

`output` is the only writer to stdout and stderr. Two exceptions are third-party code: clap prints its own help and parse errors (`e.print()` in `cli`), and cliclack draws install's prompts on stderr.

### I/O and the environment

Every filesystem write goes through an `io` helper. The process environment, the current directory, the user's home folder and the running binary are read in two places only: `Env::resolve` for every command, once per run, which also reads `CLAUDE_CONFIG_DIR`, and `InstallEnv::resolve`, the second resolve layer, for the inputs only install reads (`THEWAY_CHANNEL`, `THEWAY_INSTALL_DIR`, `PATH`, the running binary and the Homebrew receipt). Everything else takes what they captured: `resolve_path` takes the current directory, `path` the pointer, the dashboard the user's home.

### Resolve, plan, apply

An operation that writes is split into three steps: resolve reads every input once, plan decides every write and refusal without writing, apply performs the plan. It applies to install and uninstall, and the dashboard's workflow and prompt save and restore.

### Identifiers

Project keys, workflow and prompt names are newtypes parsed at the boundary: the command line, a route parameter, a request body. Past the boundary a function takes the newtype, never a string.

### YAML

`yaml::text` is the only saphyr parser; yaml-edit edits text in place where comments and layout must survive. One operation parses a text once: the `PARSES` counter in `yaml::text` lets a test assert it.

### The dashboard runtime

The server runs on a current-thread tokio runtime; tokio has no multi-thread feature in the build. The watch's debouncer runs on its own thread and reaches the runtime only through the broadcast channel, whose `send` does not block. A workflow or prompt save holds the home's write lock (`Ctx::writes`) from its base check to its write, with no `.await` in between. There is no lock across processes: the lock orders the dashboard's own writes only.

### Embedded assets

The plugin (`.claude-plugin/`, `commands/` and `workflows/`, no data-home file) is embedded with rust-embed and read through `assets`. The dashboard owns its own bundle: `dashboard::server` embeds the built page and its fonts, and `build.rs` fails the build when one is missing.

### The foundation layer

`error`, `ids`, `io`, `output` and `project` depend on each other in a cycle: `error` wraps `PathError`, `io`, `ids` and `output` return or print `CliError`, `project` reads through `io` and prints through `output`. The foundation layer depends on no command logic. They are one layer, below every command module and the dashboard.

### Testing

Unit tests sit in a sibling `tests.rs` per module (`foo.rs` with `foo/tests.rs`), declared as `#[cfg(test)] mod tests;`; `text` keeps its tests inline. The bun suites in `test/` run the built binary and are the black-box contract of every command.

## Lints

`Cargo.toml`'s `[lints.clippy]` denies these, and CI runs `cargo clippy --locked --all-targets -- -D warnings`:

- `print_stdout`, `print_stderr`, `dbg_macro`: output goes through `output`.
- `exit`, `panic`, `todo`, `unimplemented`, `unwrap_used`: errors are returned to `cli::run`.
- `mod_module_files`: modules are self-named (`foo.rs` beside `foo/`), never `foo/mod.rs`.
- `allow_attributes_without_reason`: every `#[allow]` says why.
- `disallowed_methods`, configured in `clippy.toml`: the `std::fs` writes (the `io` helpers instead), the `std::env` readers (`Env` instead), `std::io::stdout` and `std::io::stderr` (`output` instead), and `std::process::exit`.

The sanctioned sites carry `#[expect(clippy::disallowed_methods, reason = "…")]` on the narrowest item: `io`'s write helpers, `Env::resolve` and its private readers, `output`'s writers and terminal probe, and `InstallEnv::resolve`. Each test module declaration carries `#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]`; `clippy.toml` allows unwrap, panic and print in tests. No other `allow` or `expect` is in the crate.

`expect_used` stays off: its only hits are the literal regexes compiled in `LazyLock` statics, whose `expect` can only fail on a typo that the first test run catches.

`build.rs` is linted with the crate. Its `main` returns its error instead of panicking; its `println!` lines are Cargo's protocol, which clippy exempts in build scripts.

A bun test in `test/lint.test.ts` keeps this document's code map in step with the modules declared in `lib.rs` and in each module root.
