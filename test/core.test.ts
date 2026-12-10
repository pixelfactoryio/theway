import { afterEach, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { parse } from "yaml"
import { matrixOf } from "../src/core/language-schema"
import { AUTHORITY, type Fixtures, fixtures, put, runAsync, slowGitDir, THEWAY_BIN, until } from "./helpers"

const homes: string[] = []

function home(): string {
  const dir = mkdtempSync(join(tmpdir(), "theway-core-"))
  homes.push(dir)
  return dir
}

function run(dir: string, ...args: string[]) {
  return spawnSync(THEWAY_BIN, args, {
    encoding: "utf-8",
    env: { ...process.env, THEWAY_HOME: dir },
  })
}

afterEach(() => {
  for (const d of homes.splice(0)) rmSync(d, { recursive: true, force: true })
})

test("--version and -V print the package version", () => {
  const dir = home()
  const expected = JSON.parse(readFileSync(join(import.meta.dirname, "..", "package.json"), "utf-8")).version
  for (const flag of ["--version", "-V"]) {
    const r = run(dir, flag)
    expect(r.status).toBe(0)
    expect(r.stdout).toBe(`${expected}\n`)
    expect(r.stderr).toBe("")
  }
})

test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "a command run from a removed directory prints one theway line and exits 1",
  () => {
    const dir = home()
    const gone = mkdtempSync(join(tmpdir(), "theway-gone-"))
    homes.push(gone)
    const res = spawnSync("sh", ["-c", 'cd "$1" && rmdir "$1" && exec "$2" project', "sh", gone, THEWAY_BIN], {
      encoding: "utf-8",
      env: { ...process.env, THEWAY_HOME: dir },
    })
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toStartWith("theway: cannot read the current directory: ")
    expect(res.stderr.split("\n")).toHaveLength(2)
    expect(res.stderr.split("\n").some((line) => /^\s+at/.test(line))).toBe(false)
  },
)

test("theway init is an unknown command and exits 1", () => {
  const r = run(home(), "init", "src")
  expect(r.status).toBe(1)
  expect(r.stderr).toContain("error: unknown command 'init'")
})

test("config, standards and context are unknown commands and exit 1", () => {
  for (const args of [["config"], ["standards", "engineering"], ["context", "engineering"]]) {
    const r = run(home(), ...args)
    expect([r.status, r.stdout]).toEqual([1, ""])
    expect(r.stderr).toStartWith(`error: unknown command '${args[0]}'\n`)
  }
})

test("list, archive, change, task, next-id and validate-id are unknown commands and exit 1", () => {
  for (const name of ["list", "archive", "change", "task", "next-id", "validate-id"]) {
    const r = run(home(), name)
    expect([r.status, r.stdout]).toEqual([1, ""])
    expect(r.stderr).toStartWith(`error: unknown command '${name}'\n`)
  }
})

test("a typo of a command suggests the closest command", () => {
  for (const [typo, closest] of [
    ["instal", "install"],
    ["uninstal", "uninstall"],
    ["workflw", "workflow"],
  ]) {
    const r = run(home(), typo as string)
    expect([r.status, r.stdout, r.stderr]).toEqual([
      1,
      "",
      `error: unknown command '${typo}'\n(Did you mean ${closest}?)\n`,
    ])
  }
})

/** Runs the CLI with only HOME (and USERPROFILE), PATH, XDG_CONFIG_HOME and the given THEWAY_HOME set. */
function runPath(root: string, opts: { env?: string; pointer?: string }, ...args: string[]) {
  const config = join(root, "config")
  if (opts.pointer !== undefined) put(join(config, "theway", "home"), `${opts.pointer}\n`)
  return spawnSync(THEWAY_BIN, ["path", ...args], {
    encoding: "utf-8",
    env: {
      HOME: join(root, "home"),
      USERPROFILE: join(root, "home"),
      PATH: process.env.PATH,
      XDG_CONFIG_HOME: config,
      ...(opts.env !== undefined ? { THEWAY_HOME: opts.env } : {}),
    },
  })
}

test("path resolves the home from env, then the pointer, then ~/.theway", () => {
  const root = home()
  const cases: [{ env?: string; pointer?: string }, string, string][] = [
    [{ env: "/env/home" }, resolve("/env/home"), "env"],
    [{ pointer: "/pointer/home" }, resolve("/pointer/home"), "pointer"],
    [{ env: "/same", pointer: "/same" }, resolve("/same"), "env"],
    [{}, join(root, "home", ".theway"), "default"],
  ]
  for (const [opts, expected, source] of cases) {
    rmSync(join(root, "config"), { recursive: true, force: true })
    const res = runPath(root, opts, "--verbose")
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(`${expected}\n`)
    expect(res.stderr).toBe(`theway: home ${expected} (from ${source})\n`)
  }
})

test("path ignores an empty THEWAY_HOME and an empty pointer", () => {
  const root = home()
  const res = runPath(root, { env: "", pointer: "  " })
  expect(res.stdout).toBe(`${join(root, "home", ".theway")}\n`)
  expect(res.stderr).toBe("")
})

test("path warns when THEWAY_HOME and the pointer differ, naming both sources, and prints the env value", () => {
  const root = home()
  const res = runPath(root, { env: "/env/home", pointer: "/pointer/home" })
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${resolve("/env/home")}\n`)
  const lines = res.stderr.trimEnd().split("\n")
  expect(lines.length).toBe(1)
  expect(lines[0]).toContain(`${resolve("/env/home")} (from env)`)
  expect(lines[0]).toContain(`${resolve("/pointer/home")} (from pointer)`)
})

test("path prints the home on one stdout line", () => {
  const root = home()
  const h = resolve("/h")
  const res = runPath(root, { env: "/h" })
  expect([res.status, res.stdout, res.stderr]).toEqual([0, `${h}\n`, ""])
  const verbose = runPath(root, { pointer: "/p" }, "--verbose")
  expect(verbose.stdout).toBe(`${resolve("/p")}\n`)
  expect(verbose.stderr).toBe(`theway: home ${resolve("/p")} (from pointer)\n`)
})

test("path warns once when the installed plugin is another version, and not when it is the same or absent", () => {
  const dir = home()
  const claude = home()
  const version = JSON.parse(readFileSync(join(import.meta.dirname, "..", "package.json"), "utf-8")).version
  const plugin = join(claude, "skills", "theway")
  const manifest = join(plugin, ".claude-plugin", "plugin.json")
  const runWith = () =>
    spawnSync(THEWAY_BIN, ["path"], {
      encoding: "utf-8",
      env: { ...process.env, THEWAY_HOME: dir, CLAUDE_CONFIG_DIR: claude },
    })

  const absent = runWith()
  expect(absent.status).toBe(0)
  expect(absent.stdout).toBe(`${dir}\n`)
  expect(absent.stderr).toBe("")

  put(manifest, JSON.stringify({ name: "theway", version: "0.0.1" }))
  const other = runWith()
  expect(other.status).toBe(0)
  expect(other.stdout).toBe(`${dir}\n`)
  expect(other.stderr).toBe(
    `theway: warning: the plugin in ${plugin} is 0.0.1 and theway is ${version}; run theway install, then /reload-plugins\n`,
  )

  put(manifest, JSON.stringify({ name: "theway", version }))
  const same = runWith()
  expect(same.status).toBe(0)
  expect(same.stderr).toBe("")
})

const PROJECT_REASON = 'must be letters, digits and "-", at most 200 characters'

test("path takes no argument and no --project", () => {
  const root = home()
  for (const args of [["add-foo"], ["--project", "p"]]) {
    const res = runPath(root, { env: "/h" }, ...args)
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toStartWith(`error: unexpected argument '${args[0]}' found`)
  }
})

test("path prints the home the pointer names when THEWAY_HOME is unset", () => {
  const root = home()
  const data = join(root, "data")
  put(join(root, "config", "theway", "home"), `${data}\n`)
  const res = spawnSync(THEWAY_BIN, ["path"], {
    encoding: "utf-8",
    env: {
      HOME: join(root, "home"),
      USERPROFILE: join(root, "home"),
      PATH: process.env.PATH,
      XDG_CONFIG_HOME: join(root, "config"),
    },
  })
  expect([res.status, res.stdout, res.stderr]).toEqual([0, `${data}\n`, ""])
})

test("authority prints the built-in rule and reads no file of the home", () => {
  const empty = home()
  const res = run(empty, "authority")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, AUTHORITY, ""])
  const dir = home()
  put(join(dir, ".shipped.json"), `${JSON.stringify({ "standards/authority.md": "x" })}\n`)
  put(join(dir, "standards", "authority.md"), "# Authority\n\n- my own text\n")
  put(join(dir, "standards", "authority.default.md"), "# Authority\n\n- shipped\n")
  const own = run(dir, "authority")
  expect([own.status, own.stdout, own.stderr]).toEqual([0, AUTHORITY, ""])
})

/** The environment of a child that runs git in `cwd`: every `GIT_*` variable removed. */
function gitFreeEnv(dir: string): Record<string, string | undefined> {
  const env: Record<string, string | undefined> = { ...process.env, THEWAY_HOME: dir }
  for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k]
  return env
}

function runIn(cwd: string, dir: string, ...args: string[]) {
  return spawnSync(THEWAY_BIN, args, { cwd, encoding: "utf-8", env: gitFreeEnv(dir) })
}

function git(cwd: string, ...args: string[]): void {
  const res = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], {
    cwd,
    encoding: "utf-8",
    env: gitFreeEnv(""),
  })
  if (res.status !== 0) throw new Error(res.stderr)
}

const keyFor = (root: string): string => root.replace(/[^A-Za-z0-9]/g, "-")

/** The physical path of `p` as the project root takes it: the long-name form on Windows. */
const physical = (p: string): string => (process.platform === "win32" ? realpathSync.native(p) : realpathSync(p))

test("project derives one key for a repository, its subfolder and a linked worktree", () => {
  const dir = home()
  const tmp = physical(home())
  const main = join(tmp, "my.repo")
  mkdirSync(join(main, "sub"), { recursive: true })
  git(main, "init", "-q")
  git(main, "commit", "-q", "--allow-empty", "-m", "init")
  git(main, "worktree", "add", "-q", join(tmp, "wt"))
  const key = keyFor(main)
  const expected = `key: ${key}\ndir: ${join(dir, "projects", key)}\n`
  for (const cwd of [main, join(main, "sub"), join(tmp, "wt")]) {
    const res = runIn(cwd, dir, "project")
    expect([res.status, res.stdout, res.stderr]).toEqual([0, expected, ""])
  }
  expect(key).toMatch(/^[A-Za-z0-9-]+-my-repo$/)
})

test.skipIf(process.platform !== "win32")(
  "project derives one key from a repository's 8.3 temp path and its subfolder: the long-name form's",
  () => {
    const dir = home()
    // Under os.tmpdir(), which holds the 8.3 form (C:\Users\RUNNER~1\…) on the Windows runner.
    const repo = home()
    mkdirSync(join(repo, "sub"))
    git(repo, "init", "-q")
    const key = keyFor(realpathSync.native(repo))
    const expected = `key: ${key}\ndir: ${join(dir, "projects", key)}\n`
    for (const cwd of [repo, join(repo, "sub")]) {
      const res = runIn(cwd, dir, "project")
      expect([res.status, res.stdout, res.stderr]).toEqual([0, expected, ""])
    }
  },
)

test("project derives the key from the current directory outside git", () => {
  const dir = home()
  const cwd = join(physical(home()), "not_git")
  mkdirSync(cwd, { recursive: true })
  const key = keyFor(cwd)
  const res = runIn(cwd, dir, "project")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, `key: ${key}\ndir: ${join(dir, "projects", key)}\n`, ""])
})

test("project takes --project over the derived key and exits 1 for an invalid or too long key", () => {
  const dir = home()
  const ok = run(dir, "project", "--project", "abc-1")
  expect([ok.status, ok.stdout, ok.stderr]).toEqual([0, `key: abc-1\ndir: ${join(dir, "projects", "abc-1")}\n`, ""])
  const bad = run(dir, "project", "--project", "a/b")
  expect([bad.status, bad.stdout, bad.stderr]).toEqual([1, "", `theway: invalid project 'a/b': ${PROJECT_REASON}\n`])
  const long = "a".repeat(201)
  const over = run(dir, "project", "--project", long)
  expect([over.status, over.stdout, over.stderr]).toEqual([
    1,
    "",
    `theway: invalid project '${long}': ${PROJECT_REASON}\n`,
  ])
  let cwd = physical(home())
  while (cwd.length <= 200) cwd = join(cwd, "d".repeat(40))
  mkdirSync(cwd, { recursive: true })
  const derived = runIn(cwd, dir, "project")
  expect([derived.status, derived.stdout, derived.stderr]).toEqual([
    1,
    "",
    `theway: project key for ${cwd} is longer than 200 characters; pass --project <key>\n`,
  ])
  const given = runIn(cwd, dir, "project", "--project", "abc-1")
  expect(given.stdout).toBe(`key: abc-1\ndir: ${join(dir, "projects", "abc-1")}\n`)
})

test("project without --project prints the derived key and its folder under projects/", () => {
  const dir = home()
  const cwd = physical(home())
  git(cwd, "init", "-q")
  const key = keyFor(cwd)
  mkdirSync(join(dir, "projects", key), { recursive: true })
  const res = runIn(cwd, dir, "project")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, `key: ${key}\ndir: ${join(dir, "projects", key)}\n`, ""])
})

test("a second repository whose key is already claimed is refused", () => {
  const tmp = physical(home())
  const first = join(tmp, "x", "a-b")
  const second = join(tmp, "x", "a", "b")
  for (const repo of [first, second]) {
    mkdirSync(repo, { recursive: true })
    git(repo, "init", "-q")
    git(repo, "commit", "-q", "--allow-empty", "-m", "init")
  }
  const dir = home()
  const key = keyFor(first)
  const folder = join(dir, "projects", key)
  runIn(first, dir, "project")
  expect(existsSync(folder)).toBe(false)
  mkdirSync(folder, { recursive: true })
  expect(runIn(first, dir, "project").status).toBe(0)
  expect(readFileSync(join(folder, "root"), "utf-8")).toBe(`${first}\n`)
  const refused = runIn(second, dir, "project")
  expect([refused.status, refused.stdout, refused.stderr]).toEqual([
    1,
    "",
    `theway: project key ${key} is used by ${first}; pass --project <key> to use another key for ${second}\n`,
  ])
  expect(runIn(second, dir, "project", "--project", key).status).toBe(0)
  mkdirSync(join(dir, "projects", "other"), { recursive: true })
  expect(runIn(second, dir, "project", "--project", "other").status).toBe(0)
  expect(existsSync(join(dir, "projects", "other", "root"))).toBe(false)
})

// ---- theway.workflow/v1beta1 ----

const FIXTURE_HOME = join(import.meta.dirname, "fixtures", "home")

/** A home whose `workflows/` and `prompts/` are copies of the fixture ones in `test/fixtures/home/`. */
function fixtureHome(): string {
  const dir = home()
  for (const folder of ["workflows", "prompts"]) {
    for (const f of readdirSync(join(FIXTURE_HOME, folder)))
      put(join(dir, folder, f), readFileSync(join(FIXTURE_HOME, folder, f), "utf-8"))
  }
  return dir
}

type V1beta1Run = { label: string; with: Record<string, string>; prompt: string }
type V1beta1Step = {
  uses: string
  file: string
  runs: V1beta1Run[]
  on_fail: { uses: string; with: Record<string, string>; prompt: string } | null
  tries: number | null
}
type V1beta1Doc = { resolved: boolean; inputs: Record<string, { value: string | null }>; steps: V1beta1Step[] }

const v1beta1 = (dir: string, ...args: string[]) => run(dir, "workflow", "--project", "p", ...args)
const v1beta1Doc = (dir: string, ...args: string[]): V1beta1Doc =>
  JSON.parse(v1beta1(dir, ...args).stdout) as V1beta1Doc

test("v1beta1: agents without --input prints resolved false, six steps, the review matrix and the triage on-fail", () => {
  const dir = fixtureHome()
  const res = v1beta1(dir, "agents")
  expect([res.status, res.stderr]).toEqual([0, ""])
  const doc = JSON.parse(res.stdout) as V1beta1Doc
  expect(doc.resolved).toBe(false)
  expect(doc.inputs.change?.value).toBeNull()
  expect(doc.steps.map((s) => s.uses)).toEqual([
    "prompts/branch.md",
    "prompts/implement.md",
    "prompts/review.md",
    "prompts/triage.md",
    "prompts/open-pr.md",
    "prompts/ci.md",
  ])
  expect(doc.steps[2]?.runs.map((r) => r.label)).toEqual([
    "3.review[prompts/conformance.md]",
    "3.review[prompts/correctness.md]",
  ])
  expect([doc.steps[3]?.on_fail?.uses, doc.steps[3]?.tries]).toEqual(["prompts/fix-review.md", 1])
  expect(doc.steps[1]?.runs[0]?.prompt).toContain("${{ inputs.change }}")
})

/** `test/fixtures/agents-resolved.json` with each `<home>/<a>/<b>` string value as `join(dir, "<a>", "<b>")`. */
function agentsResolved(dir: string): { name: unknown; file: unknown; inputs: unknown; steps: unknown[] } {
  const text = readFileSync(join(import.meta.dirname, "fixtures", "agents-resolved.json"), "utf-8")
  return JSON.parse(text, (_, v: unknown) => {
    const m = typeof v === "string" ? /^<home>\/([^/]+)\/([^/]+)$/.exec(v) : null
    return m !== null ? join(dir, m[1] as string, m[2] as string) : v
  })
}

test("v1beta1: the resolved agents workflow matches test/fixtures/agents-resolved.json", () => {
  const dir = fixtureHome()
  const res = v1beta1(dir, "agents", "--input", "change=add-foo")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${JSON.stringify(agentsResolved(dir), null, 2)}\n`)
})

test("v1beta1: --compact prints the resolved workflow without prompt text, descriptions or the as-written with", () => {
  const dir = fixtureHome()
  const res = v1beta1(dir, "agents", "--input", "change=add-foo", "--compact")
  expect([res.status, res.stderr]).toEqual([0, ""])
  const doc = JSON.parse(res.stdout) as Record<string, unknown> & { steps: Record<string, unknown>[] }
  const full = agentsResolved(dir)
  expect(Object.keys(doc)).toEqual([
    "name",
    "file",
    "uses",
    "commit",
    "resolved",
    "rules",
    "runs_on",
    "inputs",
    "steps",
  ])
  expect([doc.name, doc.file, doc.uses, doc.resolved, doc.runs_on, doc.inputs]).toEqual([
    full.name,
    full.file,
    null,
    true,
    "agents",
    full.inputs,
  ])
  expect(doc.steps.map((s) => Object.keys(s))).toEqual(
    doc.steps.map(() => ["index", "uses", "file", "root", "runs_on", "model", "matrix", "runs", "on_fail", "tries"]),
  )
  expect(doc.steps[1]).toEqual({
    index: 1,
    uses: "prompts/implement.md",
    file: join(dir, "prompts", "implement.md"),
    root: null,
    runs_on: "agents",
    model: "opus",
    matrix: null,
    runs: [{ label: "2.implement", with: { change: "add-foo", commit: "yes" } }],
    on_fail: null,
    tries: null,
  })
  expect(doc.steps[2]?.runs).toEqual([
    { label: "3.review[prompts/conformance.md]", with: { change: "add-foo", lens: "prompts/conformance.md" } },
    { label: "3.review[prompts/correctness.md]", with: { change: "add-foo", lens: "prompts/correctness.md" } },
  ])
  expect(doc.steps[3]?.on_fail).toEqual({
    uses: "prompts/fix-review.md",
    file: join(dir, "prompts", "fix-review.md"),
    root: null,
    model: "opus",
    label: "4.fix-review",
    with: { change: "add-foo" },
  })
  expect(res.stdout).not.toContain('"prompt"')
  expect(JSON.stringify(doc.steps)).not.toContain('"description"')
  expect(res.stdout.length).toBeLessThan(full.steps.length * 1000)
})

test("v1beta1: --compact checks the workflow as without it", () => {
  const dir = fixtureHome()
  for (const args of [["agents", "--input", "nope=1"], ["agents", "--input", "change="], ["missing"]]) {
    const plain = v1beta1(dir, ...args)
    const compact = v1beta1(dir, ...args, "--compact")
    expect(plain.status).toBe(1)
    expect([compact.status, compact.stderr, compact.stdout]).toEqual([1, plain.stderr, ""])
  }
  const unresolved = JSON.parse(v1beta1(dir, "agents", "--compact").stdout) as V1beta1Doc
  expect([unresolved.resolved, unresolved.inputs.change?.value]).toEqual([false, null])
})

test("v1beta1: prompt files with CRLF line endings or a leading BOM resolve like their LF version", () => {
  const dir = fixtureHome()
  const lf = v1beta1(dir, "agents", "--input", "change=add-foo")
  expect([lf.status, lf.stderr]).toEqual([0, ""])
  const prompts = join(dir, "prompts")
  const originals = readdirSync(prompts).map(
    (f) => [join(prompts, f), readFileSync(join(prompts, f), "utf-8")] as const,
  )
  for (const rewrite of [(t: string) => t.replaceAll("\n", "\r\n"), (t: string) => `\uFEFF${t}`]) {
    for (const [path, text] of originals) put(path, rewrite(text))
    const res = v1beta1(dir, "agents", "--input", "change=add-foo")
    expect([res.status, res.stderr, res.stdout]).toEqual([0, "", lf.stdout])
  }
})

test("v1beta1: workflow --help shows no default for --input", () => {
  const res = run(home(), "workflow", "--help")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain("--input <name=value>")
  expect(res.stdout).not.toContain("(default: [])")
})

test("v1beta1: other ${{ … }} text in a prompt body is kept as written", () => {
  const dir = fixtureHome()
  const ci = join(dir, "prompts", "ci.md")
  put(ci, `${readFileSync(ci, "utf-8")}\nThe commit is \${{ github.sha }}.\n`)
  const res = v1beta1(dir, "agents", "--input", "change=add-foo")
  expect(res.status).toBe(0)
  const doc = JSON.parse(res.stdout) as V1beta1Doc
  expect(doc.steps[5]?.runs[0]?.prompt).toContain("${{ github.sha }}")
})

test("v1beta1: develop, engineering and engineering-light resolve", () => {
  const dir = fixtureHome()
  for (const name of ["develop", "engineering", "engineering-light"]) {
    expect([name, v1beta1(dir, name).status]).toEqual([name, 0])
  }
  const develop = v1beta1Doc(dir, "develop", "--input", "change=add-foo")
  expect(develop.steps[0]?.runs[0]?.with).toEqual({ change: "add-foo", commit: "no" })
})

test("v1beta1: --input refuses an undeclared input, and an input with no pattern takes any value", () => {
  const dir = fixtureHome()
  const any = v1beta1(dir, "agents", "--input", "change=Bad_ID")
  expect([any.status, any.stderr]).toEqual([0, ""])
  expect((JSON.parse(any.stdout) as V1beta1Doc).inputs.change?.value).toBe("Bad_ID")
  const nope = v1beta1(dir, "agents", "--input", "nope=x")
  expect(nope.status).toBe(1)
  expect(nope.stderr).toContain("theway: --input nope: workflows/agents.yaml declares no such input\n")
})

test("workflow exits 1 with invalid workflow name for a name that is not one", () => {
  const dir = fixtureHome()
  for (const name of ["Agents", "a_b", "a--b", "a\nb"]) {
    const res = v1beta1(dir, name)
    expect([name, res.status, res.stdout, res.stderr]).toEqual([
      name,
      1,
      "",
      `theway: invalid workflow name '${name.replace("\n", "\\n")}'\n`,
    ])
  }
})

test("workflow with no name exits 1 through the argument parser and reads no workflow file", () => {
  const dir = fixtureHome()
  put(join(dir, "workflows", "broken.yaml"), "version: [\n")
  const res = v1beta1(dir)
  expect([res.status, res.stdout]).toEqual([1, ""])
  expect(res.stderr.split("\n").slice(0, 2)).toEqual([
    "error: the following required arguments were not provided:",
    "  <name>",
  ])
  expect(res.stderr).not.toContain("broken")
})

test("workflow exits 1 on a v1 file with the line naming the new version, and the other workflows still resolve", () => {
  const dir = fixtureHome()
  put(join(dir, "workflows", "old.yaml"), "version: theway.workflow/v1\ndescription: Old\nsteps:\n  - implement:\n")
  const old = v1beta1(dir, "old")
  expect([old.status, old.stdout, old.stderr]).toEqual([
    1,
    "",
    "theway: workflows/old.yaml: theway.workflow/v1 is no longer read: rewrite it as theway.workflow/v1beta1\n",
  ])
  const agents = v1beta1(dir, "agents")
  expect([agents.status, agents.stderr]).toEqual([0, ""])
})

test("workflow exits 1 on a file of the previous version with the line naming the current version", () => {
  const dir = fixtureHome()
  put(join(dir, "workflows", "old.yaml"), "version: theway.workflow/v1beta\ndescription: Old\nsteps:\n  - implement:\n")
  const old = v1beta1(dir, "old")
  expect([old.status, old.stdout, old.stderr]).toEqual([
    1,
    "",
    "theway: workflows/old.yaml: version: must be theway.workflow/v1beta1\n",
  ])
})

test("steps is no longer a command", () => {
  const res = run(home(), "steps")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe("error: unknown command 'steps'\n")
})

const T_HEAD = `version: theway.workflow/v1beta1
description: t
inputs:
  change: {description: c, required: true}
runs-on: agents
`
const OPEN_PR = "  - uses: prompts/open-pr.md\n    with:\n      change: ${{ inputs.change }}\n"

/** Writes `workflows/t.yaml` and runs `theway workflow t`. */
function tWorkflow(dir: string, text: string) {
  put(join(dir, "workflows", "t.yaml"), text)
  return v1beta1(dir, "t")
}

/** Replaces `from` by `to` in the fixture prompt `name`. */
function editPrompt(dir: string, name: string, from: string, to: string): void {
  const path = join(dir, "prompts", `${name}.md`)
  const text = readFileSync(path, "utf-8")
  expect(text).toContain(from)
  put(path, text.replace(from, to))
}

test("v1beta1: each mistake gives one line naming its place, and nothing on stdout", () => {
  const cases: [string, string, ((dir: string) => void)?][] = [
    [`${T_HEAD}steps:\n  - uses: prompts/nope.md\n`, "workflows/t.yaml: steps[0].uses: "],
    [`${T_HEAD}steps:\n${OPEN_PR}    on-fail: prompts/nope.md\n    tries: 1\n`, "workflows/t.yaml: steps[0].on-fail: "],
    [
      `${T_HEAD}steps:\n${OPEN_PR}      nope: x\n`,
      "workflows/t.yaml: steps[0].with: prompts/open-pr.md declares no input nope",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/open-pr.md\n`,
      "workflows/t.yaml: steps[0].with: required input change is not set",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/open-pr.md\n    with:\n      change: \${{ inputs.nope }}\n`,
      "workflows/t.yaml: steps[0].with: ${{ inputs.nope }}",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/review.md\n    with:\n      change: \${{ inputs.change }}\n      lens: \${{ matrix.lens }}\n`,
      "workflows/t.yaml: steps[0].with: ${{ matrix.lens }}",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/triage.md\n    matrix:\n      lens: [a]\n    with:\n      change: \${{ inputs.change }}\n    on-fail:\n      uses: prompts/fix-review.md\n      with:\n        change: \${{ matrix.lens }}\n    tries: 1\n`,
      "workflows/t.yaml: steps[0].on-fail.with: ${{ matrix.lens }}",
    ],
    [
      `${T_HEAD}steps:\n${OPEN_PR}`,
      "prompts/open-pr.md: body: ${{ inputs.nope }}",
      (dir) => editPrompt(dir, "open-pr", "# Open the PR", "# Open the PR ${{ inputs.nope }}"),
    ],
    [`${T_HEAD}steps:\n${OPEN_PR}    on-fail: prompts/fix-ci.md\n`, "workflows/t.yaml: steps[0].on-fail: "],
    [`${T_HEAD}steps:\n${OPEN_PR}    tries: 1\n`, "workflows/t.yaml: steps[0].tries: "],
    [`${T_HEAD}steps:\n${OPEN_PR}    on-fail: prompts/fix-ci.md\n    tries: 0\n`, "workflows/t.yaml: steps[0].tries: "],
    [
      `${T_HEAD}steps:\n${OPEN_PR}    on-fail: prompts/fix-ci.md\n    tries: 11\n`,
      "workflows/t.yaml: steps[0].tries: ",
    ],
    [`${T_HEAD}steps:\n${OPEN_PR}    foo: 1\n`, "workflows/t.yaml: steps[0].foo: "],
    [`${T_HEAD}steps:\n  - with:\n      change: x\n`, "workflows/t.yaml: steps[0]: uses is required"],
    [`${T_HEAD}steps: []\n`, "workflows/t.yaml: steps: "],
    [`${T_HEAD}steps:\n${OPEN_PR}    matrix:\n      a: [x]\n      b: [y]\n`, "workflows/t.yaml: steps[0].matrix: "],
    [`${T_HEAD}steps:\n${OPEN_PR}    matrix:\n      a: []\n`, "workflows/t.yaml: steps[0].matrix: "],
    [
      `${T_HEAD}steps:\n  - uses: prompts/review.md\n    matrix:\n      lens: [x]\n      other: [y]\n    with:\n      change: \${{ inputs.change }}\n      lens: \${{ matrix.lens }}\n`,
      "workflows/t.yaml: steps[0].matrix: must be a map with exactly one key",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/review.md\n    matrix:\n      lens: []\n    with:\n      change: \${{ inputs.change }}\n      lens: \${{ matrix.other }}\n`,
      "workflows/t.yaml: steps[0].matrix: lens must be a non-empty list of strings",
    ],
    [
      `${T_HEAD}steps:\n  - uses: prompts/branch.md\n    with:\n      change: \${{ inputs.change }}\n`,
      "workflows/t.yaml: steps[0].model: ",
    ],
    [`${T_HEAD.replace("description: t\n", "")}steps:\n${OPEN_PR}`, "workflows/t.yaml: description: "],
    [`${T_HEAD.replace("runs-on: agents\n", "")}steps:\n${OPEN_PR}`, "workflows/t.yaml: runs-on: "],
    [`${T_HEAD.replace("runs-on: agents\n", "runs-on: cloud\n")}steps:\n${OPEN_PR}`, "workflows/t.yaml: runs-on: "],
    [`${T_HEAD}steps:\n  - uses: prompts/conformance.md\n`, "prompts/conformance.md: header: "],
    [
      `${T_HEAD}steps:\n${OPEN_PR}`,
      "prompts/open-pr.md: foo: unknown key",
      (dir) => editPrompt(dir, "open-pr", "model: sonnet\n", "model: sonnet\nfoo: 1\n"),
    ],
    [
      `${T_HEAD}steps:\n${OPEN_PR}`,
      "prompts/open-pr.md: inputs.change: ",
      (dir) => editPrompt(dir, "open-pr", "    required: true\n", "    required: true\n    default: x\n"),
    ],
  ]
  for (const [text, place, setup] of cases) {
    const dir = fixtureHome()
    setup?.(dir)
    const res = tWorkflow(dir, text)
    const lines = res.stderr.split("\n").filter((l) => l !== "")
    expect([place, res.status, res.stdout, lines.length]).toEqual([place, 1, "", 1])
    expect(lines[0]?.startsWith(`theway: ${place}`)).toBe(true)
  }
})

test("v1beta1: two mistakes in one file give two lines, in file order", () => {
  const dir = fixtureHome()
  const res = tWorkflow(
    dir,
    `${T_HEAD}steps:\n${OPEN_PR}    tries: 0\n    on-fail: prompts/fix-ci.md\n${OPEN_PR}    foo: 1\n`,
  )
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    "theway: workflows/t.yaml: steps[0].tries: must be an integer from 1 to 10\ntheway: workflows/t.yaml: steps[1].foo: unknown key\n",
  )
})

test("v1beta1: a required prompt input written empty or null is not set, never a type error", () => {
  for (const value of [' ""', ""]) {
    const dir = fixtureHome()
    const res = tWorkflow(dir, `${T_HEAD}steps:\n  - uses: prompts/open-pr.md\n    with:\n      change:${value}\n`)
    expect([res.status, res.stdout, res.stderr]).toEqual([
      1,
      "",
      "theway: workflows/t.yaml: steps[0].with: required input change is not set\n",
    ])
  }
})

test("v1beta1: an optional prompt input written empty or null is the empty string, not its default", () => {
  for (const value of [' ""', ""]) {
    const dir = fixtureHome()
    const path = join(dir, "workflows", "develop.yaml")
    const text = readFileSync(path, "utf-8")
    expect(text).toContain('commit: "no"')
    put(path, text.replace('commit: "no"', `commit:${value}`))
    const doc = v1beta1Doc(dir, "develop", "--input", "change=add-foo")
    expect(doc.steps[0]?.runs[0]?.with).toEqual({ change: "add-foo", commit: "" })
  }
})

test("v1beta1: a required workflow input given empty is not given", () => {
  const dir = fixtureHome()
  const res = v1beta1(dir, "engineering-light", "--input", "request=")
  expect([res.status, res.stdout, res.stderr]).toEqual([
    1,
    "",
    "theway: --input request: required input is not given\n",
  ])
  const change = v1beta1(dir, "agents", "--input", "change=")
  expect([change.status, change.stdout, change.stderr]).toEqual([
    1,
    "",
    "theway: --input change: required input is not given\n",
  ])
})

test("v1beta1: type on an input, whatever its value, and default on a workflow are unknown keys", () => {
  const dir = fixtureHome()
  for (const value of ["text", "change"]) {
    const head = T_HEAD.replace("{description: c, required: true}", `{description: c, type: ${value}}`)
    const res = tWorkflow(dir, `${head}steps:\n${OPEN_PR}`)
    expect([value, res.status, res.stdout, res.stderr]).toEqual([
      value,
      1,
      "",
      "theway: workflows/t.yaml: inputs.change: unknown key type\n",
    ])
  }
  const res = tWorkflow(dir, `${T_HEAD}default: true\nsteps:\n${OPEN_PR}`)
  expect([res.status, res.stdout, res.stderr]).toEqual([1, "", "theway: workflows/t.yaml: default: unknown key\n"])
})

/** Writes `workflows/t.yaml` with `inputs` and one `prompts/ci.md` step, and runs `theway workflow t` with `args`. */
function inputsWorkflow(dir: string, inputs: string, ...args: string[]) {
  put(
    join(dir, "workflows", "t.yaml"),
    `version: theway.workflow/v1beta1\ndescription: t\ninputs:\n${inputs}runs-on: agents\nsteps:\n  - uses: prompts/ci.md\n`,
  )
  return v1beta1(dir, "t", ...args)
}

test("v1beta1: an input's pattern checks each --input value, and the document prints pattern and each before value", () => {
  const dir = fixtureHome()
  const x = "  x: {description: x, pattern: '^v[0-9]+$'}\n"
  const ok = inputsWorkflow(dir, x, "--input", "x=v12")
  expect([ok.status, ok.stderr]).toEqual([0, ""])
  const input = (JSON.parse(ok.stdout) as { inputs: Record<string, Record<string, unknown>> }).inputs.x
  expect(Object.keys(input ?? {})).toEqual(["description", "required", "default", "pattern", "each", "value"])
  expect([input?.pattern, input?.each, input?.value]).toEqual(["^v[0-9]+$", false, "v12"])
  const compact = inputsWorkflow(dir, x, "--input", "x=v12", "--compact")
  expect((JSON.parse(compact.stdout) as { inputs: unknown }).inputs).toEqual({ x: input })
  expect(inputsWorkflow(dir, x, "--input", "x=12")).toMatchObject({
    status: 1,
    stdout: "",
    stderr: "theway: --input x: must match ^v[0-9]+$\n",
  })
  expect(inputsWorkflow(dir, x, "--input", "x=").status).toBe(0)
})

test("v1beta1: an empty --input value is an input not given", () => {
  const dir = fixtureHome()
  const x = "  x: {description: a version, default: v1, pattern: '^v[0-9]+$'}\n"
  const res = inputsWorkflow(dir, x, "--input", "x=", "--compact")
  expect([res.status, res.stderr]).toEqual([0, ""])
  expect((JSON.parse(res.stdout) as V1beta1Doc).inputs.x?.value).toBe("v1")
  const c = "  c: {description: c, default: add-thing}\n"
  const change = inputsWorkflow(dir, c, "--input", "c=", "--compact")
  expect([change.status, change.stderr]).toEqual([0, ""])
  expect((JSON.parse(change.stdout) as V1beta1Doc).inputs.c?.value).toBe("add-thing")
  // With no default, the value is empty and no rule checks it.
  const bare = "  b: {description: b}\n  p: {description: p, pattern: '^v$'}\n"
  const none = inputsWorkflow(dir, bare, "--input", "b=", "--input", "p=", "--compact")
  expect([none.status, none.stderr]).toEqual([0, ""])
  const inputs = (JSON.parse(none.stdout) as V1beta1Doc).inputs
  expect([inputs.b?.value, inputs.p?.value]).toEqual(["", ""])
})

test("v1beta1: pattern and each print their declaration lines, each for its case only", () => {
  const dir = fixtureHome()
  const cases: [string, string][] = [
    ["  x: {description: x, pattern: ''}\n", "inputs.x: pattern must be a non-empty string"],
    ["  x: {description: x, pattern: '('}\n", "inputs.x: pattern is not a valid regular expression"],
    ["  x: {description: x, default: '1', pattern: '^v'}\n", "inputs.x: default must match pattern"],
    ["  x: {description: x, each: yes}\n", "inputs.x: each must be true or false"],
    [
      "  a: {description: a, each: true}\n  b: {description: b, each: true}\n",
      "inputs.b: each is already set by input a",
    ],
  ]
  for (const [inputs, line] of cases) {
    expect([inputs, inputsWorkflow(dir, inputs)]).toMatchObject([
      inputs,
      { status: 1, stdout: "", stderr: `theway: workflows/t.yaml: ${line}\n` },
    ])
  }
  const fine = inputsWorkflow(
    dir,
    "  c: {description: c, each: true, default: add-foo, pattern: '^add-'}\n  x: {description: x, default: v1, pattern: '^v'}\n",
  )
  expect([fine.status, fine.stderr]).toEqual([0, ""])
  expect((JSON.parse(fine.stdout) as { inputs: Record<string, { each: boolean }> }).inputs.c?.each).toBe(true)
})

test("v1beta1: pattern on a prompt header's input stays an unknown key", () => {
  const dir = fixtureHome()
  editPrompt(dir, "ci", "model: sonnet\n", "model: sonnet\ninputs:\n  x:\n    description: x\n    pattern: '^a'\n")
  const res = inputsWorkflow(dir, "  x: {description: x}\n")
  expect([res.status, res.stderr]).toEqual([1, "theway: prompts/ci.md: inputs.x: unknown key pattern\n"])
})

test("v1beta1: a name or key with a newline stays on one error line", () => {
  const dir = fixtureHome()
  const input = v1beta1(dir, "agents", "--input", "no\npe=x")
  expect([input.status, input.stderr.split("\n")[0]]).toEqual([
    1,
    "theway: --input no\\npe: workflows/agents.yaml declares no such input",
  ])
  const res = tWorkflow(dir, `${T_HEAD}"fo\\no": 1\nsteps:\n${OPEN_PR}      "ba\\nr": x\n    "ba\\nz": 1\n`)
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    [
      "theway: workflows/t.yaml: fo\\no: unknown key",
      "theway: workflows/t.yaml: steps[0].with: prompts/open-pr.md declares no input ba\\nr",
      "theway: workflows/t.yaml: steps[0].ba\\nz: unknown key",
      "",
    ].join("\n"),
  )
})

test("v1beta1: a project copy of a prompt replaces the global one for that project only", () => {
  const dir = fixtureHome()
  const own = join(dir, "projects", "p", "prompts", "review.md")
  put(own, readFileSync(join(dir, "prompts", "review.md"), "utf-8").replace("# Review", "# Project review"))
  const mine = v1beta1Doc(dir, "agents", "--input", "change=add-foo").steps[2] as V1beta1Step
  expect([mine.file, mine.runs[0]?.prompt.startsWith("# Project review")]).toEqual([own, true])
  const other = JSON.parse(
    run(dir, "workflow", "--project", "q", "agents", "--input", "change=add-foo").stdout,
  ) as V1beta1Doc
  expect([other.steps[2]?.file, other.steps[2]?.runs[0]?.prompt.startsWith("# Review")]).toEqual([
    join(dir, "prompts", "review.md"),
    true,
  ])
})

test("matrixOf takes one param key with a non-empty list of strings", () => {
  const cases: [string, { key: string; values: string[] } | null][] = [
    ["lens: [a, b]", { key: "lens", values: ["a", "b"] }],
    ["a: [x]\nb: [y]", null],
    ["a: []", null],
    ["Lens: [a]", null],
    ["true: [a]", { key: "true", values: ["a"] }],
    ["lens: [1]", null],
    ["lens: a", null],
    ["nope", null],
  ]
  for (const [matrix, expected] of cases) {
    const root: unknown = parse(matrix, { mapAsMap: true })
    const got = matrixOf(root instanceof Map ? [...root.entries()] : [])
    expect([matrix, got]).toEqual([matrix, expected])
  }
})

// ---- A prompt of another repository by ref, locked with `theway lock` from a fixture repository ----

const TAG_PROMPT =
  "---\ndescription: Tag the release\nmodel: sonnet\ninputs:\n  version:\n    description: v\n    required: true\n---\n\nTag ${{ inputs.version }}.\n"
const FIX_TAG_PROMPT = "---\ndescription: Fix the tag\nmodel: opus\n---\n\nFix the tag.\n"
const REMOTE_HEAD = "version: theway.workflow/v1beta1\ndescription: t\nruns-on: agents\nsteps:\n"
const REMOTE_STEP = "  - uses: acme/tools/prompts/tag.md@v1\n    with:\n      version: v2\n"
/** Each test locks a fixture repository with git, which can be slow on Windows. */
const LOCKING = 60_000

/** A fixture home with `acme/tools@v1` locked by `theway lock` from a fixture repository; its commit's cache folder. */
function lockedHome(): { dir: string; root: string; sha: string } {
  const dir = fixtureHome()
  const fx = fixtures()
  try {
    const repo = fx.repo("acme", "tools")
    const sha = repo.commit("one", { "prompts/tag.md": TAG_PROMPT, "prompts/fix-tag.md": FIX_TAG_PROMPT })
    repo.git("tag", "v1")
    const res = spawnSync(THEWAY_BIN, ["lock", "acme/tools@v1"], { cwd: dir, encoding: "utf-8", env: fx.env(dir) })
    expect([res.status, res.stderr]).toEqual([0, ""])
    return { dir, root: join(dir, "cache", "acme", "tools", sha), sha }
  } finally {
    fx.remove()
  }
}

test(
  "v1beta1: a step of a locked repository resolves from the cache, with its root and its file name as label",
  () => {
    const { dir, root } = lockedHome()
    const res = tWorkflow(dir, `${REMOTE_HEAD}  - uses: prompts/ci.md\n${REMOTE_STEP}`)
    expect([res.status, res.stderr]).toEqual([0, ""])
    const doc = JSON.parse(res.stdout) as { steps: (V1beta1Step & { root: string | null })[] }
    const step = doc.steps[1]
    expect([step?.uses, step?.file, step?.root, step?.runs.map((r) => [r.label, r.prompt])]).toEqual([
      "acme/tools/prompts/tag.md@v1",
      join(root, "prompts", "tag.md"),
      root,
      [["2.tag", "Tag v2.\n"]],
    ])
    expect(doc.steps[0]?.root).toBeNull()
    const compact = JSON.parse(v1beta1(dir, "t", "--compact").stdout) as typeof doc
    expect([compact.steps[1]?.root, Object.keys(compact.steps[1] ?? {}).slice(0, 4)]).toEqual([
      root,
      ["index", "uses", "file", "root"],
    ])
  },
  LOCKING,
)

test(
  "v1beta1: a fix of a locked repository resolves as a string and as a map, with its own root",
  () => {
    const { dir, root } = lockedHome()
    for (const onFail of [
      "    on-fail: acme/tools/prompts/fix-tag.md@v1\n",
      "    on-fail:\n      uses: acme/tools/prompts/fix-tag.md@v1\n",
    ]) {
      const res = tWorkflow(dir, `${REMOTE_HEAD}  - uses: prompts/ci.md\n${onFail}    tries: 1\n`)
      expect([res.status, res.stderr]).toEqual([0, ""])
      const step = (JSON.parse(res.stdout) as { steps: Record<string, unknown>[] }).steps[0] as Record<string, unknown>
      expect([step.root, step.on_fail]).toEqual([
        null,
        {
          uses: "acme/tools/prompts/fix-tag.md@v1",
          file: join(root, "prompts", "fix-tag.md"),
          root,
          description: "Fix the tag",
          model: "opus",
          with: {},
          label: "1.fix-tag",
          prompt: "Fix the tag.\n",
        },
      ])
    }
  },
  LOCKING,
)

test(
  "v1beta1: a remote uses missing from its commit, with a bad header or input, or not of the grammar gives its line",
  () => {
    const { dir, root } = lockedHome()
    // A file of the same path in the home or the project folder is never read for a remote uses.
    put(join(dir, "prompts", "nope.md"), FIX_TAG_PROMPT)
    put(join(dir, "projects", "p", "prompts", "nope.md"), FIX_TAG_PROMPT)
    put(join(root, "prompts", "bad.md"), "no header\n")
    const cases: [string, string][] = [
      [
        "  - uses: prompts/ci.md\n    on-fail: acme/tools/prompts/nope.md@v1\n    tries: 1\n",
        `workflows/t.yaml: steps[0].on-fail: prompts/nope.md not found in acme/tools@v1 (${root})`,
      ],
      [
        "  - uses: acme/tools/prompts/bad.md@v1\n",
        "acme/tools/prompts/bad.md@v1: header: missing; a prompt a workflow uses starts with a --- line, YAML holding a description, and a --- line",
      ],
      [
        `${REMOTE_STEP}      nope: x\n`,
        "workflows/t.yaml: steps[0].with: acme/tools/prompts/tag.md@v1 declares no input nope",
      ],
      [
        "  - uses: acme/tools/prompts/tag.yaml@v1\n",
        "workflows/t.yaml: steps[0].uses: must be prompts/<name>.md, <name> lowercase letters and digits in words separated by single hyphens, or <owner>/<repo>/<path>.md@<ref>",
      ],
    ]
    for (const [steps, line] of cases) {
      const res = tWorkflow(dir, `${REMOTE_HEAD}${steps}`)
      expect([res.status, res.stdout, res.stderr]).toEqual([1, "", `theway: ${line}\n`])
    }
  },
  LOCKING,
)

// ---- A ref locked on its first use ----

type FirstUse = {
  dir: string
  fx: Fixtures
  /** Runs `theway workflow --project p <args>` with the fixture repositories in place of GitHub. */
  check: (...args: string[]) => { status: number | null; stdout: string; stderr: string }
  /** What `theway lock` lists. */
  listing: () => string
}

/** A fixture home with nothing locked and a fixture base to make repositories in; the caller removes the base. */
function firstUse(): FirstUse {
  const dir = fixtureHome()
  const fx = fixtures()
  const spawn = (args: string[]) => {
    const res = spawnSync(THEWAY_BIN, args, { cwd: dir, encoding: "utf-8", env: fx.env(dir) })
    return { status: res.status, stdout: res.stdout, stderr: res.stderr.replace(/\r\n/g, "\n") }
  }
  return {
    dir,
    fx,
    check: (...args) => spawn(["workflow", "--project", "p", ...args]),
    listing: () => spawn(["lock"]).stdout,
  }
}

const lockedLine = (key: string, sha: string): string => `theway: warning: ${key}: locked to ${sha}\n`

test(
  "v1beta1: a ref that is not locked is locked on its first use with one warning, stays at its commit, and a commit the cache lost is fetched again",
  () => {
    const { dir, fx, check, listing } = firstUse()
    try {
      const repo = fx.repo("acme", "tools")
      const sha = repo.commit("one", { "prompts/tag.md": TAG_PROMPT })
      repo.git("tag", "v1")
      const root = join(dir, "cache", "acme", "tools", sha)
      put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}${REMOTE_STEP}`)

      const first = check("t", "--compact")
      expect([first.status, first.stderr]).toEqual([0, lockedLine("acme/tools@v1", sha)])
      const doc = JSON.parse(first.stdout) as { steps: { file: string; root: string | null }[] }
      expect(doc.steps.map((s) => [s.file, s.root])).toEqual([
        [join(root, "prompts", "tag.md"), root],
        [join(root, "prompts", "tag.md"), root],
      ])
      expect(listing()).toBe(`acme/tools@v1  ${sha}  cached\n`)

      // The tag moves: the entry does not, and a check with GitHub out of reach passes, as it fetches nothing.
      const moved = repo.commit("two", { "prompts/tag.md": TAG_PROMPT.replace("Tag ", "Tag now ") })
      repo.git("tag", "-f", "v1")
      expect(moved).not.toBe(sha)
      const again = v1beta1(dir, "t", "--compact")
      expect([again.status, again.stderr, again.stdout]).toEqual([0, "", first.stdout])

      rmSync(root, { recursive: true, force: true })
      const restored = check("t", "--compact")
      expect([restored.status, restored.stderr, restored.stdout]).toEqual([
        0,
        `theway: warning: acme/tools@v1: restored ${sha}\n`,
        first.stdout,
      ])
      expect(listing()).toBe(`acme/tools@v1  ${sha}  cached\n`)
    } finally {
      fx.remove()
    }
  },
  LOCKING,
)

test(
  "v1beta1: a workflow by ref and a pointer lock on first use the repository they name and each one it uses, in the order read",
  () => {
    const { dir, fx, check, listing } = firstUse()
    try {
      const tools = fx.repo("acme", "tools")
      const toolsSha = tools.commit("one", { "prompts/tag.md": TAG_PROMPT })
      tools.git("tag", "v1")
      const flows = fx.repo("acme", "flows")
      const flowsSha = flows.commit("one", {
        "workflows/release.yaml": `${REMOTE_HEAD}${REMOTE_STEP}`,
      })
      flows.git("tag", "v1")
      const ref = "acme/flows/workflows/release.yaml@v1"
      const lines = lockedLine("acme/flows@v1", flowsSha) + lockedLine("acme/tools@v1", toolsSha)
      const listed = `acme/flows@v1  ${flowsSha}  cached\nacme/tools@v1  ${toolsSha}  cached\n`

      const byRef = check(ref, "--compact")
      expect([byRef.status, byRef.stderr]).toEqual([0, lines])
      expect((JSON.parse(byRef.stdout) as { name: string }).name).toBe(ref)
      expect(listing()).toBe(listed)

      for (const key of ["acme/flows@v1", "acme/tools@v1"]) expect(run(dir, "unlock", key).status).toBe(0)
      expect(listing()).toBe("No repository is locked.\n")
      put(join(dir, "workflows", "rel.yaml"), `version: theway.workflow/v1beta1\ndescription: Release\nuses: ${ref}\n`)
      const pointer = check("rel", "--compact")
      expect([pointer.status, pointer.stderr]).toEqual([0, lines])
      expect((JSON.parse(pointer.stdout) as { uses: string | null }).uses).toBe(ref)
      expect(listing()).toBe(listed)
    } finally {
      fx.remove()
    }
  },
  LOCKING,
)

test(
  "v1beta1: a first use that cannot lock gives the line of theway lock under each use, tries a ref once, and keeps what it locked",
  () => {
    const { dir, fx, check, listing } = firstUse()
    try {
      const repo = fx.repo("acme", "tools")
      const sha = repo.commit("one", { "prompts/tag.md": TAG_PROMPT })
      repo.git("tag", "v1")
      put(
        join(dir, "workflows", "t.yaml"),
        `${REMOTE_HEAD}${REMOTE_STEP}  - uses: acme/none/prompts/tag.md@v1\n  - uses: acme/none/prompts/tag.md@v1\n  - uses: acme/tools/prompts/tag.md@v9\n`,
      )
      const res = check("t")
      expect([res.status, res.stdout]).toEqual([1, ""])
      const head =
        lockedLine("acme/tools@v1", sha) +
        "theway: workflows/t.yaml: steps[1].uses: acme/none@v1: cannot read https://github.com/acme/none\n" +
        "theway: workflows/t.yaml: steps[2].uses: acme/none@v1: cannot read https://github.com/acme/none\n" +
        "theway: workflows/t.yaml: steps[3].uses: acme/tools@v9: https://github.com/acme/tools has no tag or branch v9\n"
      expect(res.stderr.slice(0, head.length)).toBe(head)
      // What git said of acme/none follows once: the ref was tried once for its two uses.
      const details = res.stderr.slice(head.length)
      expect(details).not.toBe("")
      expect(details).not.toContain("theway:")
      expect(details.split("\n").filter((l) => l.includes("acme/none")).length < 2).toBe(true)
      expect(listing()).toBe(`acme/tools@v1  ${sha}  cached\n`)
      // A workflow by ref has its ref as written as the place.
      const byRef = check("acme/tools/workflows/release.yaml@v9")
      expect([byRef.status, byRef.stdout, byRef.stderr]).toEqual([
        1,
        "",
        "theway: acme/tools/workflows/release.yaml@v9: acme/tools@v9: https://github.com/acme/tools has no tag or branch v9\n",
      ])
    } finally {
      fx.remove()
    }
  },
  LOCKING,
)

test.skipIf(process.platform === "win32")(
  "v1beta1: a ref another process locked meanwhile gives no warning",
  async () => {
    const { dir, fx } = firstUse()
    const slow = slowGitDir()
    try {
      const repo = fx.repo("acme", "tools")
      const sha = repo.commit("one", { "prompts/tag.md": TAG_PROMPT })
      repo.git("tag", "v1")
      put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}`)
      const slowEnv = fx.env(dir)
      slowEnv.PATH = `${slow}:${slowEnv.PATH ?? ""}`
      const a = runAsync(THEWAY_BIN, ["lock", "acme/tools@v1"], { cwd: dir, env: slowEnv })
      const cache = join(dir, "cache")
      await until(() => existsSync(cache) && readdirSync(cache).some((n) => n.startsWith(".tmp-")))
      const b = await runAsync(THEWAY_BIN, ["workflow", "--project", "p", "t", "--compact"], {
        cwd: dir,
        env: fx.env(dir),
      })
      expect((await a).stdout).toBe(`acme/tools@v1: locked to ${sha}\n`)
      expect([b.status, b.stderr]).toEqual([
        0,
        `theway: warning: waiting for the file lock on ${join(cache, ".lock")}\n`,
      ])
    } finally {
      rmSync(slow, { recursive: true, force: true })
      fx.remove()
    }
  },
  LOCKING,
)

test(
  "v1beta1: a broken lock file gives its own lines once, and a workflow with no remote uses resolves as before",
  () => {
    const { dir } = lockedHome()
    put(join(dir, "lock.yaml"), "version: nope\nrepositories: {}\n")
    const res = tWorkflow(dir, `${REMOTE_HEAD}${REMOTE_STEP}${REMOTE_STEP}`)
    expect([res.status, res.stdout, res.stderr]).toEqual([
      1,
      "",
      "theway: lock.yaml: version: must be theway.lock/v1beta1\n",
    ])
    const broken = v1beta1(dir, "agents", "--input", "change=add-foo")
    expect([broken.status, broken.stderr]).toEqual([0, ""])
    expect(broken.stdout).toBe(`${JSON.stringify(agentsResolved(dir), null, 2)}\n`)
    rmSync(join(dir, "lock.yaml"))
    expect(v1beta1(dir, "agents", "--input", "change=add-foo").stdout).toBe(broken.stdout)
  },
  LOCKING,
)

test(
  "v1beta1: a workflow with remote uses resolves with no git on the PATH",
  () => {
    const { dir } = lockedHome()
    put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}`)
    const empty = home()
    // Windows spells it Path: every spelling goes.
    const noPath = Object.fromEntries(Object.entries(process.env).filter(([k]) => k.toUpperCase() !== "PATH"))
    const res = spawnSync(THEWAY_BIN, ["workflow", "--project", "p", "t"], {
      encoding: "utf-8",
      env: { ...noPath, THEWAY_HOME: dir, PATH: empty },
    })
    expect([res.status, res.stderr]).toEqual([0, ""])
  },
  LOCKING,
)

// ---- A workflow of another repository by ref, and a workflow that points to one ----

const RELEASE = "acme/tools/workflows/release.yaml@v1"
const RELEASE_YAML = `version: theway.workflow/v1beta1
description: Tag and publish a release
inputs:
  version:
    description: v
    required: true
  channel:
    description: c
    required: true
    pattern: ^(stable|beta)$
runs-on: agents
steps:
  - uses: prompts/tag.md
    with:
      version: \${{ inputs.version }}
    on-fail: prompts/fix-tag.md
    tries: 1
  - uses: acme/tools/prompts/tag.md@v1
    with:
      version: \${{ inputs.channel }}
`
const POINTER = `version: theway.workflow/v1beta1\ndescription: Release\nuses: ${RELEASE}\n`

/** A fixture home with `acme/tools@v1` locked by `theway lock` from a fixture repository holding a workflow. */
function lockedReleaseHome(): { dir: string; root: string; sha: string } {
  const dir = fixtureHome()
  const fx = fixtures()
  try {
    const repo = fx.repo("acme", "tools")
    const sha = repo.commit("one", {
      "prompts/tag.md": TAG_PROMPT,
      "prompts/fix-tag.md": FIX_TAG_PROMPT,
      "workflows/release.yaml": RELEASE_YAML,
    })
    repo.git("tag", "v1")
    const res = spawnSync(THEWAY_BIN, ["lock", "acme/tools@v1"], { cwd: dir, encoding: "utf-8", env: fx.env(dir) })
    expect([res.status, res.stderr]).toEqual([0, ""])
    return { dir, root: join(dir, "cache", "acme", "tools", sha), sha }
  } finally {
    fx.remove()
  }
}

test(
  "v1beta1: a workflow by ref resolves from the cache, its name the ref, its prompts read from the repository only",
  () => {
    const { dir, root } = lockedReleaseHome()
    // The home's own prompts/tag.md is never read for a workflow of a repository.
    put(join(dir, "prompts", "tag.md"), "---\ndescription: Home tag\nmodel: haiku\n---\n\nHome.\n")
    const res = v1beta1(dir, RELEASE, "--input", "version=v2", "--input", "channel=beta", "--compact")
    expect([res.status, res.stderr]).toEqual([0, ""])
    const doc = JSON.parse(res.stdout) as Record<string, unknown> & {
      steps: (V1beta1Step & { root: string | null; on_fail: { root: string | null } | null })[]
    }
    expect([doc.name, doc.file, doc.uses]).toEqual([RELEASE, join(root, "workflows", "release.yaml"), null])
    expect(doc.steps.map((s) => [s.uses, s.file, s.root])).toEqual([
      ["prompts/tag.md", join(root, "prompts", "tag.md"), root],
      ["acme/tools/prompts/tag.md@v1", join(root, "prompts", "tag.md"), root],
    ])
    expect(doc.steps[0]?.on_fail?.root).toBe(root)
    const full = JSON.parse(v1beta1(dir, RELEASE, "--input", "version=v2", "--input", "channel=beta").stdout) as {
      steps: V1beta1Step[]
    }
    expect(full.steps[0]?.runs[0]?.prompt).toBe("Tag v2.\n")
  },
  LOCKING,
)

test(
  "v1beta1: a pointer resolves as its target with its presets, and --input wins",
  () => {
    const { dir } = lockedReleaseHome()
    put(join(dir, "workflows", "rel.yaml"), `${POINTER}with:\n  channel: stable\n`)
    const res = v1beta1(dir, "rel", "--input", "version=v2", "--compact")
    expect([res.status, res.stderr]).toEqual([0, ""])
    const doc = JSON.parse(res.stdout) as {
      name: string
      file: string
      uses: string | null
      inputs: Record<string, { required: boolean; default: string | null; value: string | null }>
      steps: { runs: { with: Record<string, string> }[] }[]
    }
    expect([doc.name, doc.file, doc.uses]).toEqual(["rel", join(dir, "workflows", "rel.yaml"), RELEASE])
    expect(doc.inputs.channel).toMatchObject({ required: false, default: "stable", value: "stable" })
    expect(doc.steps[1]?.runs[0]?.with).toEqual({ version: "stable" })
    const over = JSON.parse(v1beta1(dir, "rel", "--input", "version=v2", "--input", "channel=beta").stdout) as {
      inputs: Record<string, { value: string | null }>
      description: string
    }
    expect([over.inputs.channel?.value, over.description]).toEqual(["beta", "Release"])
  },
  LOCKING,
)

test(
  "v1beta1: <owner>/<repo>/<name>@<ref> is the repository's workflows/<name>.yaml, as a ref and as a pointer's uses",
  () => {
    const { dir, root } = lockedReleaseHome()
    const short = "acme/tools/release@v1"
    const args = ["--input", "version=v2", "--input", "channel=beta", "--compact"]
    const res = v1beta1(dir, short, ...args)
    expect([res.status, res.stderr]).toEqual([0, ""])
    const doc = JSON.parse(res.stdout) as Record<string, unknown>
    const full = JSON.parse(v1beta1(dir, RELEASE, ...args).stdout) as Record<string, unknown>
    expect([doc.name, doc.file]).toEqual([short, join(root, "workflows", "release.yaml")])
    expect({ ...doc, name: RELEASE }).toEqual(full)
    put(join(dir, "workflows", "rel.yaml"), `version: theway.workflow/v1beta1\ndescription: Release\nuses: ${short}\n`)
    const viaShort = v1beta1(dir, "rel", ...args)
    expect([viaShort.status, viaShort.stderr]).toEqual([0, ""])
    const pointed = JSON.parse(viaShort.stdout) as Record<string, unknown>
    put(join(dir, "workflows", "rel.yaml"), POINTER)
    const viaFull = JSON.parse(v1beta1(dir, "rel", ...args).stdout) as Record<string, unknown>
    expect(pointed.uses).toBe(short)
    expect({ ...pointed, uses: RELEASE }).toEqual(viaFull)
    const nope = v1beta1(dir, "acme/tools/nope@v1")
    expect([nope.status, nope.stdout, nope.stderr]).toEqual([
      1,
      "",
      `theway: acme/tools/nope@v1: workflows/nope.yaml not found in acme/tools@v1 (${root})\n`,
    ])
  },
  LOCKING,
)

test(
  "v1beta1: a workflow by ref and a pointer give their check lines with exit 1",
  () => {
    const { dir, root } = lockedReleaseHome()
    const rel = "workflows/rel.yaml"
    const refCases: [string, string][] = [
      [
        "acme/tools/workflows/release.md@v1",
        "invalid workflow 'acme/tools/workflows/release.md@v1': must be a workflow name, <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>",
      ],
      [
        "acme/tools/workflows/nope.yaml@v1",
        `acme/tools/workflows/nope.yaml@v1: workflows/nope.yaml not found in acme/tools@v1 (${root})`,
      ],
    ]
    for (const [arg, line] of refCases) {
      const res = v1beta1(dir, arg)
      expect([res.status, res.stdout, res.stderr]).toEqual([1, "", `theway: ${line}\n`])
    }
    const pointerCases: [string, string[]][] = [
      [`${POINTER}steps: []\n`, [`${rel}: steps: refused together with uses`]],
      [
        "version: theway.workflow/v1beta1\ndescription: R\nuses: acme/tools/x.md@v1\n",
        [`${rel}: uses: must be <owner>/<repo>/<name>@<ref> or <owner>/<repo>/<path>.yaml@<ref>`],
      ],
      [`${POINTER}with:\n  nope: x\n`, [`${rel}: with: ${RELEASE} declares no input nope`]],
      [`${POINTER}with:\n  channel: nightly\n`, [`${rel}: with.channel: must match ^(stable|beta)$`]],
      [
        `${POINTER}with:\n  channel: \${{ inputs.channel }}\n`,
        [`${rel}: with.channel: a reference is not allowed here`],
      ],
    ]
    for (const [text, lines] of pointerCases) {
      put(join(dir, "workflows", "rel.yaml"), text)
      const res = v1beta1(dir, "rel")
      expect([res.status, res.stdout, res.stderr]).toEqual([1, "", lines.map((l) => `theway: ${l}\n`).join("")])
    }
  },
  LOCKING,
)

test(
  "v1beta1: a workflow by ref reads no project",
  () => {
    const { dir } = lockedReleaseHome()
    const cwd = physical(home())
    const key = keyFor(cwd)
    const args = ["workflow", RELEASE, "--input", "version=v2", "--input", "channel=beta", "--compact"]
    // The project folder of the current directory records another root.
    put(join(dir, "projects", key, "root"), "/somewhere/else\n")
    const taken = runIn(cwd, dir, ...args)
    expect([taken.status, taken.stderr]).toEqual([0, ""])
    expect((JSON.parse(taken.stdout) as { name: string }).name).toBe(RELEASE)
    rmSync(join(dir, "projects", key, "root"))
    const free = runIn(cwd, dir, ...args)
    expect([free.status, free.stderr, free.stdout]).toEqual([0, "", taken.stdout])
    expect(readdirSync(join(dir, "projects", key))).toEqual([])
    // --project is not read: a key off its grammar is no error.
    expect(runIn(cwd, dir, ...args, "--project", "Not A Key").status).toBe(0)
    if (process.platform !== "win32") {
      // No git process runs: a git that leaves a mark is first on the PATH.
      const bin = home()
      const mark = join(bin, "ran")
      put(join(bin, "git"), `#!/bin/sh\necho "$@" >> '${mark}'\nexit 1\n`)
      chmodSync(join(bin, "git"), 0o755)
      const env = { ...gitFreeEnv(dir), PATH: `${bin}:${process.env.PATH ?? ""}` }
      const noGit = spawnSync(THEWAY_BIN, args, { cwd, encoding: "utf-8", env })
      expect([noGit.status, noGit.stderr, existsSync(mark)]).toEqual([0, "", false])
    }
  },
  LOCKING,
)

test(
  "v1beta1: a pointer gives its target's lines, then the --input lines",
  () => {
    const { dir, root } = lockedReleaseHome()
    const bad = "acme/tools/workflows/bad.yaml@v1"
    put(
      join(root, "workflows", "bad.yaml"),
      "version: theway.workflow/v1beta1\nruns-on: agents\nsteps:\n  - uses: prompts/fix-tag.md\n",
    )
    const target = `theway: ${bad}: description: must be a non-empty string\n`
    const byRef = v1beta1(dir, bad, "--input", "nope=1")
    expect([byRef.status, byRef.stdout, byRef.stderr]).toEqual([
      1,
      "",
      `${target}theway: --input nope: ${bad} declares no such input\n`,
    ])
    put(join(dir, "workflows", "p.yaml"), `version: theway.workflow/v1beta1\ndescription: P\nuses: ${bad}\n`)
    const pointer = v1beta1(dir, "p", "--input", "nope=1")
    expect([pointer.status, pointer.stdout, pointer.stderr]).toEqual([
      1,
      "",
      `${target}theway: --input nope: workflows/p.yaml declares no such input\n`,
    ])
    // With no --input, only the target's line.
    expect(v1beta1(dir, "p").stderr).toBe(target)
  },
  LOCKING,
)

// ---- A lock entry that holds a local folder, read in place ----

/** A fixture home with `acme/tools@v1` locked by `theway lock --path` to a folder holding the release files. */
function folderHome(): { dir: string; src: string } {
  const dir = fixtureHome()
  const src = home()
  put(join(src, "prompts", "tag.md"), TAG_PROMPT)
  put(join(src, "prompts", "fix-tag.md"), FIX_TAG_PROMPT)
  put(join(src, "workflows", "release.yaml"), RELEASE_YAML)
  const res = run(dir, "lock", "acme/tools@v1", "--path", src)
  expect([res.status, res.stdout, res.stderr]).toEqual([0, `acme/tools@v1: uses ${src}\n`, ""])
  return { dir, src }
}

const warned = (src: string): string => `theway: warning: acme/tools@v1 is read from ${src}\n`

test("v1beta1: a step of a folder entry resolves from the folder as it is, with one warning", () => {
  const { dir, src } = folderHome()
  const text = `${REMOTE_HEAD}${REMOTE_STEP}    on-fail: acme/tools/prompts/fix-tag.md@v1\n    tries: 1\n${REMOTE_STEP}`
  const res = tWorkflow(dir, text)
  expect([res.status, res.stderr]).toEqual([0, warned(src)])
  const doc = JSON.parse(res.stdout) as {
    steps: (V1beta1Step & { root: string | null; on_fail: { file: string; root: string | null } | null })[]
  }
  expect([doc.steps[0]?.file, doc.steps[0]?.root, doc.steps[0]?.on_fail?.root]).toEqual([
    join(src, "prompts", "tag.md"),
    src,
    src,
  ])
  put(join(src, "prompts", "tag.md"), TAG_PROMPT.replace("Tag ${{", "Edited ${{"))
  const edited = JSON.parse(v1beta1(dir, "t").stdout) as { steps: V1beta1Step[] }
  expect(edited.steps[0]?.runs[0]?.prompt).toBe("Edited v2.\n")
})

test("v1beta1: a workflow by ref and a pointer of a folder entry warn once, resolved or not", () => {
  const { dir, src } = folderHome()
  for (const args of [[RELEASE], [RELEASE, "--input", "version=v2", "--input", "channel=beta", "--compact"]]) {
    const res = v1beta1(dir, ...args)
    expect([res.status, res.stderr]).toEqual([0, warned(src)])
    expect((JSON.parse(res.stdout) as { file: string }).file).toBe(join(src, "workflows", "release.yaml"))
  }
  put(join(dir, "workflows", "rel.yaml"), POINTER)
  const res = v1beta1(dir, "rel")
  expect([res.status, res.stderr]).toEqual([0, warned(src)])
  expect((JSON.parse(res.stdout) as { resolved: boolean }).resolved).toBe(false)
})

test("v1beta1: a workflow that reads no folder prints no warning", () => {
  const { dir } = folderHome()
  // Another workflow of the home reads the folder: the named workflow prints no warning of it.
  put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}`)
  for (const args of [["agents"], ["agents", "--input", "change=add-foo"]]) {
    const res = v1beta1(dir, ...args)
    expect([res.status, res.stderr]).toEqual([0, ""])
  }
})

test("v1beta1: a folder entry whose folder is gone gives its line, and a missing file names the folder", () => {
  const { dir, src } = folderHome()
  const missing = tWorkflow(dir, `${REMOTE_HEAD}  - uses: acme/tools/prompts/nope.md@v1\n`)
  expect([missing.status, missing.stdout, missing.stderr]).toEqual([
    1,
    "",
    `theway: workflows/t.yaml: steps[0].uses: prompts/nope.md not found in acme/tools@v1 (${src})\n`,
  ])
  rmSync(src, { recursive: true })
  const gone = `acme/tools@v1 uses ${src}, which is not a folder`
  const res = tWorkflow(dir, `${REMOTE_HEAD}${REMOTE_STEP}`)
  expect([res.status, res.stdout, res.stderr]).toEqual([1, "", `theway: workflows/t.yaml: steps[0].uses: ${gone}\n`])
  const byRef = v1beta1(dir, RELEASE)
  expect([byRef.status, byRef.stdout, byRef.stderr]).toEqual([1, "", `theway: ${RELEASE}: ${gone}\n`])
})
