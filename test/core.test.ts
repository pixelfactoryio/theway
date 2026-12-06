import { afterEach, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve, sep } from "node:path"
import { parse } from "yaml"
import { matrixOf } from "../src/core/language-schema"
import { escapeRegExp, type Fixtures, fixtures, put, runAsync, slowGitDir, THEWAY_BIN, until } from "./helpers"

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

/** A `change.yaml` with one task per entry of `done`, ticked when true. */
function changeYaml(done: boolean[]): string {
  const tasks = done.map((d, i) => `  - text: task ${i + 1}\n${d ? "    done: true\n" : ""}`).join("")
  return `version: theway.change/v1beta1\ndescription: Do the thing\ntasks:\n${tasks}`
}

const EXAMPLE = `version: theway.change/v1beta1
description: Limit requests per API key with a token bucket
tasks:
  - text: Add a token bucket per API key, kept in memory
    done: true
  - text: Answer 429 with a \`Retry-After\` header when the bucket is empty
  - text: Read the limit and the burst from the settings
`

test("change prints the change of a valid change.yaml as JSON, tasks numbered from 1", () => {
  const dir = home()
  const folder = join(dir, "projects", "p", "changes", "add-x")
  put(join(folder, "change.yaml"), EXAMPLE)
  const res = run(dir, "change", "--project", "p", "add-x")
  expect([res.status, res.stderr]).toEqual([0, ""])
  expect(JSON.parse(res.stdout)).toEqual({
    id: "add-x",
    dir: folder,
    description: "Limit requests per API key with a token bucket",
    tasks: [
      { n: 1, text: "Add a token bucket per API key, kept in memory", done: true },
      { n: 2, text: "Answer 429 with a `Retry-After` header when the bucket is empty", done: false },
      { n: 3, text: "Read the limit and the burst from the settings", done: false },
    ],
  })
})

test("change prints one error line per issue and exits 1 with nothing on stdout", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "add-x", "change.yaml")
  const cases: [string | null, string[]][] = [
    [null, ["not found"]],
    [
      "phase: 1\nversion: x\ntasks:\n  - text: a\n",
      ["phase: unknown key", "version: must be theway.change/v1beta1", "description: is required"],
    ],
  ]
  for (const [text, issues] of cases) {
    rmSync(file, { force: true })
    if (text !== null) put(file, text)
    const res = run(dir, "change", "--project", "p", "add-x")
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toBe(issues.map((i) => `theway: changes/add-x/change.yaml: ${i}\n`).join(""))
  }
})

/** The comments of a YAML text, in order: each `#` that starts a line or follows a blank, to its line's end. */
const commentsOf = (text: string): string[] =>
  [...text.matchAll(/(?:^|[ \t])(#[^\r\n]*)/gm)].map((m) => (m[1] as string).trimEnd())

/** The tasks a `change.yaml` text holds: each item's text, and whether its `done` is `true`. */
function tasksOf(text: string): { text: string; done: boolean }[] {
  const doc = parse(text) as { tasks: { text: string; done?: unknown }[] }
  return doc.tasks.map((t) => ({ text: t.text, done: t.done === true }))
}

test("task done ticks the named tasks, keeps the rest of the file's text and refuses an unknown number without writing", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "add-x", "change.yaml")
  const long = "Read the limit and the burst from the settings, then document both of them in the README of the service"
  const text = `version: theway.change/v1beta1
# The work, in order.
description: Limit requests per API key
tasks:
  - text: '${long}'
  - text: Answer 429 with a \`Retry-After\` header
  - text: "Keep the bucket in memory"
`
  put(file, text)
  const bad = run(dir, "task", "done", "--project", "p", "add-x", "9")
  expect([bad.status, bad.stdout, bad.stderr]).toEqual([
    1,
    "",
    "theway: changes/add-x/change.yaml: task 9: no such task (1 to 3)\n",
  ])
  const partial = run(dir, "task", "done", "--project", "p", "add-x", "1", "9")
  expect(partial.status).toBe(1)
  expect(run(dir, "task", "done", "--project", "p", "add-x", "0").stderr).toBe(
    "theway: changes/add-x/change.yaml: task 0: not a task number\n",
  )
  expect(readFileSync(file, "utf-8")).toBe(text)

  const res = run(dir, "task", "done", "--project", "p", "add-x", "2", "3")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, "2/3 tasks done\n", ""])
  const after = readFileSync(file, "utf-8")
  expect(tasksOf(after)).toEqual([
    { text: long, done: false },
    { text: "Answer 429 with a `Retry-After` header", done: true },
    { text: "Keep the bucket in memory", done: true },
  ])
  expect(commentsOf(after)).toEqual(commentsOf(text))
  const again = run(dir, "task", "done", "--project", "p", "add-x", "2", "3")
  expect([again.status, again.stdout]).toEqual([0, "2/3 tasks done\n"])
  expect(readFileSync(file, "utf-8")).toBe(after)

  const styles = `version: theway.change/v1beta1
description: Limit requests per API key
tasks:
  - text: >-
      A long task that wraps over several lines because it is long, with \`backticks\`
      and a second line here
  - text: Read the limit and
      the burst from the settings
  - text: "double quoted
      folded"
  - text: b   # trailing
  - text: c
    done: false   # not yet
  - {text: d}
  - text: >-
      last task in block style
      at the end of the file`
  put(file, styles)
  const ticked = run(dir, "task", "done", "--project", "p", "add-x", "1", "4", "5", "6", "7")
  expect([ticked.status, ticked.stdout, ticked.stderr]).toEqual([0, "5/7 tasks done\n", ""])
  const styled = readFileSync(file, "utf-8")
  expect(tasksOf(styled)).toEqual(tasksOf(styles).map((t, i) => ({ ...t, done: [0, 3, 4, 5, 6].includes(i) })))
  expect(commentsOf(styled)).toEqual(commentsOf(styles))
  expect(styled).not.toContain("done: false")
  expect(styled).toContain("{text: d, done: true}")

  put(file, "version: x\n")
  const invalid = run(dir, "task", "done", "--project", "p", "add-x", "1")
  expect([invalid.status, invalid.stderr]).toEqual([
    1,
    "theway: changes/add-x/change.yaml: version: must be theway.change/v1beta1\ntheway: changes/add-x/change.yaml: description: is required\ntheway: changes/add-x/change.yaml: tasks: is required\n",
  ])
  expect(readFileSync(file, "utf-8")).toBe("version: x\n")
})

test("change, task done, list and archive refuse anchors and aliases, one line per use in document order", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "al", "change.yaml")
  const text =
    "version: theway.change/v1beta1\ndescription: Do a thing\ntasks:\n  - &t\n    text: one\n  - *t\n  - text: three\n"
  put(file, text)
  const lines =
    "theway: changes/al/change.yaml: tasks[0]: anchors and aliases are not allowed\ntheway: changes/al/change.yaml: tasks[1]: anchors and aliases are not allowed\n"
  for (const args of [
    ["change", "al"],
    ["task", "done", "al", "2"],
  ]) {
    const res = run(dir, ...args, "--project", "p")
    expect([res.status, res.stdout, res.stderr]).toEqual([1, "", lines])
  }
  expect(readFileSync(file, "utf-8")).toBe(text)
  expect(run(dir, "list", "--project", "p").stdout).toContain("invalid: tasks[0]: anchors and aliases are not allowed")
  const archived = run(dir, "archive", "--project", "p", "al")
  expect(archived.status).toBe(1)
  expect(archived.stderr).toContain(
    "changes/al/change.yaml: tasks[0]: anchors and aliases are not allowed\nchanges/al/change.yaml: tasks[1]: anchors and aliases are not allowed\n",
  )

  const v = "version: theway.change/v1beta1\n"
  const cases: [string, string[]][] = [
    [`${v}description: Do it\ntasks: &s\n  - text: a\n`, ["tasks: anchors and aliases are not allowed"]],
    [`&r\n${v}description: Do it\ntasks:\n  - text: a\n`, ["anchors and aliases are not allowed"]],
    [`${v}description: [&a x]\ntasks:\n  - text: a\n`, ["description: anchors and aliases are not allowed"]],
    [`${v}description: Do it\ntasks:\n  - text: {k: &a v}\n`, ["tasks[0].text: anchors and aliases are not allowed"]],
    [`${v}description: Do it\ntasks:\n  - &k text: a\n`, ["tasks[0]: anchors and aliases are not allowed"]],
    [`${v}description: Do it\nfoo: {b: &a c}\ntasks:\n  - text: a\n`, ["foo: anchors and aliases are not allowed"]],
    [
      `&k version: theway.change/v1beta1\ndescription: *k\ntasks:\n  - text: a\n`,
      ["anchors and aliases are not allowed", "description: anchors and aliases are not allowed"],
    ],
  ]
  for (const [t, issues] of cases) {
    put(file, t)
    const res = run(dir, "change", "--project", "p", "al")
    expect([res.status, res.stdout, res.stderr]).toEqual([
      1,
      "",
      issues.map((i) => `theway: changes/al/change.yaml: ${i}\n`).join(""),
    ])
  }
})

test("task done refuses an argument that is not a task number, one line per argument in order, without writing", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "t", "change.yaml")
  const text = changeYaml([false, false, false])
  put(file, text)
  const bad = run(dir, "task", "done", "--project", "p", "t", "01", "+1", "1e0", "0")
  expect([bad.status, bad.stdout]).toEqual([1, ""])
  expect(bad.stderr).toBe(
    ["01", "+1", "1e0", "0"].map((n) => `theway: changes/t/change.yaml: task ${n}: not a task number\n`).join(""),
  )
  expect(run(dir, "task", "done", "--project", "p", "t", "--", " 1").stderr).toBe(
    "theway: changes/t/change.yaml: task  1: not a task number\n",
  )
  expect(run(dir, "task", "done", "--project", "p", "t", "1", "4").stderr).toBe(
    "theway: changes/t/change.yaml: task 4: no such task (1 to 3)\n",
  )
  expect(readFileSync(file, "utf-8")).toBe(text)
})

test("task done ends the inserted line as the line it follows", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "add-x", "change.yaml")
  const text =
    "version: theway.change/v1beta1\r\n# why\r\ndescription: x\r\ntasks:\r\n  # first\r\n  - text: one # one\r\n  - text: two\r\n"
  put(file, text)
  expect(run(dir, "task", "done", "--project", "p", "add-x", "1").status).toBe(0)
  const after = readFileSync(file, "utf-8")
  expect(tasksOf(after)).toEqual([
    { text: "one", done: true },
    { text: "two", done: false },
  ])
  expect(commentsOf(after)).toEqual(commentsOf(text))
  expect(after.split("\r\n").every((l) => !l.includes("\n"))).toBe(true)
  put(file, "version: theway.change/v1beta1\r\ndescription: x\r\ntasks:\r\n  - text: one")
  expect(run(dir, "task", "done", "--project", "p", "add-x", "1").status).toBe(0)
  const last = readFileSync(file, "utf-8")
  expect(tasksOf(last)).toEqual([{ text: "one", done: true }])
  expect(last.split("\r\n").every((l) => !l.includes("\n"))).toBe(true)
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")("task done keeps the file's mode", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "changes", "add-x", "change.yaml")
  put(file, changeYaml([false, false]))
  chmodSync(file, 0o600)
  expect(run(dir, "task", "done", "--project", "p", "add-x", "1").status).toBe(0)
  expect(statSync(file).mode & 0o777).toBe(0o600)
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "task done reports a file or folder it cannot write in one line and leaves the file as it was",
  () => {
    const dir = home()
    const ro = join(dir, "projects", "p", "changes", "ro", "change.yaml")
    const text = changeYaml([false, false])
    put(ro, text)
    chmodSync(ro, 0o444)
    const res = run(dir, "task", "done", "--project", "p", "ro", "1")
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toStartWith("theway: changes/ro/change.yaml: cannot write: ")
    expect(res.stderr).toContain("Permission denied")
    expect(res.stderr.split("\n")).toHaveLength(2)
    expect(readFileSync(ro, "utf-8")).toBe(text)
    expect(statSync(ro).mode & 0o777).toBe(0o444)

    const folder = join(dir, "projects", "p", "changes", "rd")
    put(join(folder, "change.yaml"), text)
    chmodSync(folder, 0o555)
    try {
      const rd = run(dir, "task", "done", "--project", "p", "rd", "1")
      expect([rd.status, rd.stdout]).toEqual([1, ""])
      expect(rd.stderr).toStartWith("theway: changes/rd/change.yaml: cannot write: ")
      expect(rd.stderr).toContain("Permission denied")
      expect(rd.stderr.split("\n")).toHaveLength(2)
      expect(readFileSync(join(folder, "change.yaml"), "utf-8")).toBe(text)
      expect(readdirSync(folder)).toEqual(["change.yaml"])
    } finally {
      chmodSync(folder, 0o755)
    }
  },
)

// Needs a removed working directory.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "a command run from a removed directory prints one theway line and exits 1",
  () => {
    const dir = home()
    const gone = mkdtempSync(join(tmpdir(), "theway-gone-"))
    homes.push(gone)
    const res = spawnSync("sh", ["-c", 'cd "$1" && rmdir "$1" && exec "$2" task done c1 1', "sh", gone, THEWAY_BIN], {
      encoding: "utf-8",
      env: { ...process.env, THEWAY_HOME: dir },
    })
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toStartWith("theway: cannot read the current directory: ")
    expect(res.stderr.split("\n")).toHaveLength(2)
    expect(res.stderr.split("\n").some((line) => /^\s+at/.test(line))).toBe(false)
  },
)

test("change and task done validate the project and the change id", () => {
  const dir = home()
  for (const args of [["change"], ["task", "done"]]) {
    const extra = args[0] === "task" ? ["1"] : []
    expect(run(dir, ...args, "--project", "a/b", "add-x", ...extra).stderr).toBe(
      `theway: invalid project 'a/b': ${PROJECT_REASON}\n`,
    )
    expect(run(dir, ...args, "--project", "p", "..", ...extra).stderr).toBe(
      `theway: invalid change id '..': ${CHANGE_ID_REASON}\n`,
    )
  }
  const help = run(dir, "task")
  expect(help.stderr).toContain("Usage: theway task")
})

test("archive refuses open tasks and an invalid change.yaml, and archives either with --force", () => {
  const dir = home()
  const changes = join(dir, "projects", "p", "changes")
  put(
    join(changes, "add-x", "change.yaml"),
    changeYaml([true, false]).replace("task 2", ">-\n      task 2\n      second line"),
  )
  const res = run(dir, "archive", "--project", "p", "add-x")
  expect([res.status, res.stdout]).toEqual([1, ""])
  expect(res.stderr).toBe(
    "theway: add-x has open tasks — not archiving.\n2. task 2 second line\nTick them with theway task done, or re-run with --force.\n",
  )
  const forced = run(dir, "archive", "--project", "p", "add-x", "--force")
  expect(forced.status).toBe(0)
  expect(forced.stderr).toBe("theway: warning: archiving with open tasks (--force):\n2. task 2 second line\n")

  put(join(changes, "add-y", "spec.md"), "# y\n")
  const invalid = run(dir, "archive", "--project", "p", "add-y")
  expect([invalid.status, invalid.stdout]).toEqual([1, ""])
  expect(invalid.stderr).toBe(
    "theway: add-y has an invalid change.yaml — not archiving.\nchanges/add-y/change.yaml: not found\nFix it, or re-run with --force.\n",
  )
  const forcedInvalid = run(dir, "archive", "--project", "p", "add-y", "--force")
  expect([forcedInvalid.status, forcedInvalid.stderr]).toEqual([
    0,
    "theway: warning: archiving with an invalid change.yaml (--force)\n",
  ])
  expect(existsSync(join(changes, "add-y"))).toBe(false)

  put(join(changes, "add-z", "change.yaml"), changeYaml([true]))
  const done = run(dir, "archive", "--project", "p", "add-z")
  expect([done.status, done.stderr]).toEqual([0, ""])
  expect(done.stdout).toStartWith(`Archived: ${join(changes, "archive")}${sep}`)
})

test("archive refuses an id already archived today", () => {
  const dir = home()
  const spec = join(dir, "projects", "p", "changes", "add-y", "change.yaml")
  put(spec, changeYaml([true]))
  expect(run(dir, "archive", "--project", "p", "add-y").status).toBe(0)
  put(spec, changeYaml([true]))
  const res = run(dir, "archive", "--project", "p", "add-y")
  expect(res.status).toBe(1)
  expect(res.stderr).toContain("already exists — not archiving.")
  expect(existsSync(spec)).toBe(true)
})

test("theway init is an unknown command and exits 1", () => {
  const r = run(home(), "init", "src")
  expect(r.status).toBe(1)
  expect(r.stderr).toContain("error: unknown command 'init'")
})

test("a typo of a command suggests the closest command", () => {
  for (const [typo, closest] of [
    ["instal", "install"],
    ["uninstal", "uninstall"],
    ["lst", "list"],
  ]) {
    const r = run(home(), typo as string)
    expect([r.status, r.stdout, r.stderr]).toEqual([
      1,
      "",
      `error: unknown command '${typo}'\n(Did you mean ${closest}?)\n`,
    ])
  }
})

test("list prints the active and archived changes of a project", () => {
  const dir = home()
  const spec = "# Spec Analysis: Alpha\n\n**Problem:** Alpha problem.\n"
  const changes = join(dir, "projects", "p", "changes")
  put(join(changes, "add-alpha", "spec.md"), spec)
  put(join(changes, "add-alpha", "change.yaml"), changeYaml([true, false, false]))
  put(join(changes, "add-alpha", "notes.txt"), "n\n")
  put(join(changes, "add-alpha", ".hidden"), "h\n")
  mkdirSync(join(changes, "add-alpha", "sub"))
  put(join(changes, "update-beta", "spec.md"), spec)
  put(join(changes, "update-gone", "change.yaml"), "version: x\ndescription: d\ntasks: [{text: a}]\n")
  put(join(changes, "archive", "2026-01-10-add-gamma", "spec.md"), spec)
  const res = run(dir, "list", "--project", "p")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(
    "theway changes — p\n\nActive changes\n\n  add-alpha            3 files   1/3 tasks done\n  update-beta          1 files   invalid: not found\n  update-gone          1 files   invalid: version: must be theway.change/v1beta1\n\nArchived changes (1)\n\n  2026-01-10-add-gamma\n\nSummary: 3 active change(s), 1 archived.\n",
  )
})

test("list skips a change folder whose name is not a valid change id, with one warning per folder", () => {
  const dir = home()
  const changes = join(dir, "projects", "p", "changes")
  put(join(changes, "add-alpha", "change.yaml"), changeYaml([true]))
  mkdirSync(join(changes, "Bad"), { recursive: true })
  mkdirSync(join(changes, "archive", "2026-01-11-Bad"), { recursive: true })
  put(join(changes, "archive", "2026-01-10-add-gamma", "spec.md"), "S\n")
  const res = run(dir, "list", "--project", "p")
  expect(res.status).toBe(0)
  expect(res.stderr).toBe(
    "theway: warning: changes/Bad is not a valid change id; skipped\ntheway: warning: changes/archive/2026-01-11-Bad is not a valid change id; skipped\n",
  )
  expect(res.stdout).toBe(
    "theway changes — p\n\nActive changes\n\n  add-alpha            1 files   1/1 tasks done\n\nArchived changes (1)\n\n  2026-01-10-add-gamma\n\nSummary: 1 active change(s), 1 archived.\n",
  )
})

test("validate-id prints a theway-prefixed error", () => {
  const res = run(home(), "validate-id", "Add-x")
  expect([res.status, res.stdout]).toEqual([1, ""])
  expect(res.stderr).toBe(
    "theway: invalid change id 'Add-x': uppercase letters are not allowed; use lowercase kebab-case\n",
  )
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

test("path prints the home without a change id and the change folder with one, on one stdout line", () => {
  const root = home()
  const h = resolve("/h")
  expect(runPath(root, { env: "/h" }).stdout).toBe(`${h}\n`)
  expect(runPath(root, { env: "/h" }, "--project", "proj").stdout).toBe(`${h}\n`)
  const res = runPath(root, { env: "/h" }, "--project", "proj", "add-x")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${join(h, "projects", "proj", "changes", "add-x")}\n`)
  expect(res.stderr).toBe("")
  const verbose = runPath(root, { pointer: "/p" }, "--project", "proj", "add-x", "--verbose")
  expect(verbose.stdout).toBe(`${join(resolve("/p"), "projects", "proj", "changes", "add-x")}\n`)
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

const CHANGE_ID_REASON = "must be lowercase letters and digits in words separated by single hyphens"
const PROJECT_REASON = 'must be letters, digits and "-", at most 200 characters'
const LONG_REASON = "must be at most 200 characters"

test("path exits 1 with one reason for an invalid project or change id", () => {
  const root = home()
  const long = "a".repeat(201)
  const cases: [string[], string][] = [
    [["--project", ""], `theway: invalid project '': ${PROJECT_REASON}\n`],
    [["--project", "a/b"], `theway: invalid project 'a/b': ${PROJECT_REASON}\n`],
    [["--project", "."], `theway: invalid project '.': ${PROJECT_REASON}\n`],
    [["--project", ".."], `theway: invalid project '..': ${PROJECT_REASON}\n`],
    [["--project", "a_b"], `theway: invalid project 'a_b': ${PROJECT_REASON}\n`],
    [["--project", "a b"], `theway: invalid project 'a b': ${PROJECT_REASON}\n`],
    [["--project", "a\\b"], `theway: invalid project 'a\\b': ${PROJECT_REASON}\n`],
    [["--project", long], `theway: invalid project '${long}': ${PROJECT_REASON}\n`],
    [["--project", "a/b", "add-x"], `theway: invalid project 'a/b': ${PROJECT_REASON}\n`],
    [["--project", "a/b", "Add-X"], `theway: invalid project 'a/b': ${PROJECT_REASON}\n`],
    [["--project", "p", ""], "theway: invalid change id '': must not be empty\n"],
    [["--project", "p", "x/y"], `theway: invalid change id 'x/y': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "."], `theway: invalid change id '.': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", ".."], `theway: invalid change id '..': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "Add-X"], `theway: invalid change id 'Add-X': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "add--x"], `theway: invalid change id 'add--x': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "--", "-add"], `theway: invalid change id '-add': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "add-"], `theway: invalid change id 'add-': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", "add_x"], `theway: invalid change id 'add_x': ${CHANGE_ID_REASON}\n`],
    [["--project", "p", long], `theway: invalid change id '${long}': ${LONG_REASON}\n`],
  ]
  for (const [args, stderr] of cases) {
    const res = runPath(root, { env: "/h" }, ...args)
    expect(res.status).toBe(1)
    expect(res.stdout).toBe("")
    expect(res.stderr).toBe(stderr)
  }
})

test("path treats a single argument as a change id of the project", () => {
  const root = home()
  const res = runPath(root, { env: "/h" }, "--project", "My-Repo-v2", "theway")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${join(resolve("/h"), "projects", "My-Repo-v2", "changes", "theway")}\n`)
  expect(res.stderr).toBe("")
})

test("list reads the home the pointer names when THEWAY_HOME is unset", () => {
  const root = home()
  const data = join(root, "data")
  put(join(data, "projects", "p", "changes", "add-x", "change.yaml"), changeYaml([true]))
  put(join(root, "config", "theway", "home"), `${data}\n`)
  const res = spawnSync(THEWAY_BIN, ["list", "--project", "p"], {
    encoding: "utf-8",
    env: {
      HOME: join(root, "home"),
      USERPROFILE: join(root, "home"),
      PATH: process.env.PATH,
      XDG_CONFIG_HOME: join(root, "config"),
    },
  })
  expect(res.stdout).toContain("add-x                1 files   1/1 tasks done")
})

test("list and archive exit 1 with the path reason for an invalid project or change id", () => {
  const dir = home()
  const cases: [string[], string][] = []
  for (const v of ["a/b", ".", ".."]) {
    cases.push([["list", "--project", v], `theway: invalid project '${v}': ${PROJECT_REASON}\n`])
    cases.push([["archive", "--project", v, "add-x"], `theway: invalid project '${v}': ${PROJECT_REASON}\n`])
    cases.push([["archive", "--project", "p", v], `theway: invalid change id '${v}': ${CHANGE_ID_REASON}\n`])
  }
  for (const [args, stderr] of cases) {
    const res = run(dir, ...args)
    expect(res.status).toBe(1)
    expect(res.stdout).toBe("")
    expect(res.stderr).toBe(stderr)
  }
})

test("archive cannot move a folder outside the data home", () => {
  const root = home()
  const data = join(root, "home")
  mkdirSync(data, { recursive: true })
  const victim = join(root, "outside", "changes", "victim")
  mkdirSync(victim, { recursive: true })
  const res = run(data, "archive", "--project", "..", "victim")
  expect(res.status).toBe(1)
  expect(existsSync(victim)).toBe(true)
})

test("standards prints nothing and exits 0 for missing and empty folders", () => {
  const dir = home()
  for (const phase of ["engineering", "develop"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([res.status, res.stdout, res.stderr]).toEqual([0, "", ""])
  }
  mkdirSync(join(dir, "standards"), { recursive: true })
  mkdirSync(join(dir, "projects", "p", "standards"), { recursive: true })
  for (const phase of ["engineering", "develop"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([res.status, res.stdout, res.stderr]).toEqual([0, "", ""])
  }
})

test("standards prints global files before project files, each sorted, a project file replacing a global one for its phases", () => {
  const dir = home()
  const g = join(dir, "standards")
  const p = join(dir, "projects", "p", "standards")
  put(join(g, "zeta.md"), "# z\n")
  put(join(g, "alpha.md"), "# a\n")
  put(join(g, "tdd.md"), "# global tdd\n")
  put(join(g, "review.md"), "# global review\n")
  put(join(p, "tdd.md"), "# project tdd\n")
  put(join(p, "review.md"), "---\napplies_to: [develop]\n---\n# project review\n")
  put(join(p, "beta.md"), "# b\n")
  const eng = run(dir, "standards", "--project", "p", "engineering")
  expect(eng.status).toBe(0)
  expect(eng.stderr).toBe("")
  expect(eng.stdout).toBe(
    [join(g, "alpha.md"), join(g, "review.md"), join(g, "zeta.md"), join(p, "beta.md"), join(p, "tdd.md")]
      .map((l) => `${l}\n`)
      .join(""),
  )
  const dev = run(dir, "standards", "--project", "p", "develop")
  expect(dev.stdout).toBe(
    [join(g, "alpha.md"), join(g, "zeta.md"), join(p, "beta.md"), join(p, "review.md"), join(p, "tdd.md")]
      .map((l) => `${l}\n`)
      .join(""),
  )
  expect(run(dir, "standards", "--project", "other", "engineering").stdout).toBe(
    [join(g, "alpha.md"), join(g, "review.md"), join(g, "tdd.md"), join(g, "zeta.md")].map((l) => `${l}\n`).join(""),
  )
})

test("standards skips the files install ships into the global folder and their .default.md copies", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(
    join(dir, ".shipped.json"),
    `${JSON.stringify({ "standards/sre.md": "x", "templates/tech-stack-template.md": "y" })}\n`,
  )
  put(join(g, "sre.md"), "# shipped\n")
  put(join(g, "sre.default.md"), "# shipped default\n")
  put(join(g, "develop.default.md"), "# another default copy\n")
  put(join(g, "tdd.md"), "# yours\n")
  for (const phase of ["engineering", "develop"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([res.status, res.stdout, res.stderr]).toEqual([0, `${join(g, "tdd.md")}\n`, ""])
  }
  put(join(dir, "projects", "p", "standards", "sre.md"), "# project sre\n")
  expect(run(dir, "standards", "--project", "p", "develop").stdout).toBe(`${join(g, "tdd.md")}\n`)
  put(join(dir, "projects", "p", "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  expect(run(dir, "standards", "--project", "p", "develop").stdout).toBe(
    `${join(g, "tdd.md")}\n${join(dir, "projects", "p", "standards", "sre.md")}\n`,
  )
})

test("standards applies applies_to: none, both, a flow list of one phase, a block list of one phase", () => {
  const dir = home()
  const p = join(dir, "projects", "p", "standards")
  put(join(p, "a-none.md"), "# no frontmatter\n")
  put(join(p, "b-both.md"), "---\napplies_to: [engineering, develop]\n---\n")
  put(join(p, "c-flow-eng.md"), "---\ntitle: x\napplies_to: [engineering]\n---\n")
  put(join(p, "d-block-dev.md"), "---\napplies_to:\n  - develop\nother: y\n---\n")
  put(join(p, "e-nokey.md"), "---\ntitle: x\n---\n")
  const lines = (...names: string[]) => names.map((n) => `${join(p, n)}\n`).join("")
  const eng = run(dir, "standards", "--project", "p", "engineering")
  expect([eng.status, eng.stderr]).toEqual([0, ""])
  expect(eng.stdout).toBe(lines("a-none.md", "b-both.md", "c-flow-eng.md", "e-nokey.md"))
  const dev = run(dir, "standards", "--project", "p", "develop")
  expect([dev.status, dev.stderr]).toEqual([0, ""])
  expect(dev.stdout).toBe(lines("a-none.md", "b-both.md", "d-block-dev.md", "e-nokey.md"))
  const doc = run(dir, "standards", "--project", "p", "document")
  expect([doc.status, doc.stderr]).toEqual([0, ""])
  expect(doc.stdout).toBe(lines("a-none.md", "e-nokey.md"))
})

test("standards applies applies_to: [document] to document only", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "standards", "docs.md")
  put(file, "---\napplies_to: [document]\n---\n")
  for (const [phase, stdout] of [
    ["engineering", ""],
    ["develop", ""],
    ["document", `${file}\n`],
  ] as const) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, stdout, ""])
  }
})

test("standards lists a file with an invalid applies_to for no phase, with a warning", () => {
  const dir = home()
  const file = join(dir, "projects", "p", "standards", "x.md")
  put(file, "---\napplies_to: [review]\n---\n")
  for (const phase of ["engineering", "develop", "document"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect(res.status).toBe(0)
    expect(res.stdout).toBe("")
    expect(res.stderr).toBe(
      `theway: warning: ${file}: applies_to must list engineering, develop and/or document; skipped\n`,
    )
  }
})

test("standards accepts any YAML list form of applies_to: quoted, with a trailing comment, a block list with a comment", () => {
  const dir = home()
  const p = join(dir, "projects", "p", "standards")
  put(join(p, "a-quoted.md"), '---\napplies_to: ["develop"]\n---\n')
  put(join(p, "b-comment.md"), "---\napplies_to: [develop] # comment\n---\n")
  put(join(p, "c-block.md"), "---\napplies_to:\n  # the phases\n  - develop\n---\n")
  put(join(p, "d-crlf.md"), "---\r\napplies_to: [develop]\r\n---\r\n")
  put(join(p, "e-empty.md"), "---\n---\n")
  const lines = (...names: string[]) => names.map((n) => `${join(p, n)}\n`).join("")
  const dev = run(dir, "standards", "--project", "p", "develop")
  expect([dev.status, dev.stdout, dev.stderr]).toEqual([
    0,
    lines("a-quoted.md", "b-comment.md", "c-block.md", "d-crlf.md", "e-empty.md"),
    "",
  ])
  for (const phase of ["engineering", "document"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, lines("e-empty.md"), ""])
  }
})

test("standards warns on invalid YAML front matter that sets applies_to, and applies one that does not to every phase", () => {
  const dir = home()
  const p = join(dir, "projects", "p", "standards")
  const bad = join(p, "a-bad.md")
  put(bad, "---\napplies_to: [develop\n---\n")
  put(join(p, "b-nokey.md"), "---\ntitle: a: b\n---\n")
  for (const phase of ["engineering", "develop", "document"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([
      phase,
      0,
      `${join(p, "b-nokey.md")}\n`,
      `theway: warning: ${bad}: applies_to must list engineering, develop and/or document; skipped\n`,
    ])
  }
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "standards skips an unreadable file with a warning and lists the others",
  () => {
    const dir = home()
    const p = join(dir, "projects", "p", "standards")
    put(join(p, "a.md"), "x\n")
    put(join(p, "b.md"), "x\n")
    put(join(p, "c.md"), "x\n")
    chmodSync(join(p, "b.md"), 0o000)
    for (const phase of ["engineering", "develop"]) {
      const res = run(dir, "standards", "--project", "p", phase)
      expect(res.status).toBe(0)
      expect(res.stdout).toBe(`${join(p, "a.md")}\n${join(p, "c.md")}\n`)
      expect(res.stderr).toMatch(
        new RegExp(`^theway: warning: ${escapeRegExp(join(p, "b.md"))}: cannot be read: [^\\n]+; skipped\\n$`),
      )
    }
  },
)

test("standards ignores subfolders and non-.md files", () => {
  const dir = home()
  put(join(dir, "standards", "notes.txt"), "x\n")
  put(join(dir, "standards", "sub", "nested.md"), "x\n")
  mkdirSync(join(dir, "standards", "dir.md"), { recursive: true })
  put(join(dir, "projects", "p", "standards", "sub", "nested.md"), "x\n")
  put(join(dir, "projects", "p", "standards", "keep.md"), "x\n")
  const res = run(dir, "standards", "--project", "p", "develop")
  expect([res.status, res.stdout, res.stderr]).toEqual([
    0,
    `${join(dir, "projects", "p", "standards", "keep.md")}\n`,
    "",
  ])
})

test("standards exits 1 for an invalid project or an invalid phase", () => {
  const dir = home()
  put(join(dir, "standards", "g.md"), "x\n")
  const cases: [string[], string][] = [
    [["--project", "a/b", "develop"], `theway: invalid project 'a/b': ${PROJECT_REASON}\n`],
    [["--project", "..", "develop"], `theway: invalid project '..': ${PROJECT_REASON}\n`],
    [["--project", "", "develop"], `theway: invalid project '': ${PROJECT_REASON}\n`],
    [["--project", "a/b", "review"], `theway: invalid project 'a/b': ${PROJECT_REASON}\n`],
    [["--project", "p", "review"], "theway: invalid phase 'review': must be engineering, develop or document\n"],
  ]
  for (const [args, stderr] of cases) {
    const res = run(dir, "standards", ...args)
    expect(res.status).toBe(1)
    expect(res.stdout).toBe("")
    expect(res.stderr).toBe(stderr)
  }
})

test("standards reads a project named data, templates or standards from its own folder under projects/", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(join(g, "g.md"), "x\n")
  for (const project of ["data", "templates", "standards"]) {
    const own = join(dir, "projects", project, "standards", "own.md")
    put(own, "x\n")
    put(join(dir, project, "standards", "old.md"), "x\n")
    const eng = run(dir, "standards", "--project", project, "engineering")
    expect([eng.status, eng.stdout, eng.stderr]).toEqual([0, `${join(g, "g.md")}\n${own}\n`, ""])
  }
})

test("standards lists the enabled opt-in and user standards per phase, from the global and the project config", () => {
  const dir = home()
  const g = join(dir, "standards")
  const p = join(dir, "projects", "p", "standards")
  for (const name of ["interaction.md", "develop.md", "core-principles.md", "sre.md", "quality.md"]) {
    put(join(g, name), "---\napplies_to: [develop]\n---\n")
  }
  put(join(g, "alpha.md"), "---\napplies_to: [engineering]\n---\n")
  put(join(g, "dev.md"), "---\napplies_to: [develop]\n---\n")
  put(join(g, "off.md"), "x\n")
  put(join(p, "beta.md"), "x\n")
  put(join(p, "gamma.md"), "x\n")
  put(
    join(dir, "config.yaml"),
    "standards:\n  core_principles:\n    enabled: true\n  web_development:\n    enabled: true\n  quality:\n    enabled: true\n  off:\n    enabled: false\n",
  )
  put(
    join(dir, "projects", "p", "config.yaml"),
    "standards:\n  quality:\n    enabled: false\n  sre:\n    enabled: true\n  gamma:\n    enabled: false\n",
  )
  const lines = (...paths: string[]) => paths.map((l) => `${l}\n`).join("")
  const cases: [string, string, string][] = [
    ["p", "engineering", lines(join(g, "alpha.md"), join(p, "beta.md"))],
    ["p", "develop", lines(join(g, "core-principles.md"), join(g, "dev.md"), join(g, "sre.md"), join(p, "beta.md"))],
    ["p", "document", lines(join(p, "beta.md"))],
    ["other", "engineering", lines(join(g, "alpha.md"))],
    ["other", "develop", lines(join(g, "core-principles.md"), join(g, "dev.md"), join(g, "quality.md"))],
    ["other", "document", ""],
  ]
  for (const [project, phase, stdout] of cases) {
    const res = run(dir, "standards", "--project", project, phase)
    expect([project, phase, res.status, res.stdout, res.stderr]).toEqual([project, phase, 0, stdout, ""])
  }
})

test("standards takes a project sre.md as a user standard that the sre switch turns on, replacing the global one for its phases", () => {
  const dir = home()
  put(join(dir, "config.yaml"), readFileSync(join(import.meta.dirname, "..", "plugin", "home", "config.yaml"), "utf-8"))
  put(join(dir, "standards", "sre.md"), "# global sre\n")
  const own = join(dir, "projects", "p", "standards", "sre.md")
  put(own, "---\napplies_to: [develop]\n---\n")
  for (const phase of ["engineering", "develop", "document"]) {
    expect(run(dir, "standards", "--project", "p", phase).stdout).toBe("")
  }
  put(join(dir, "projects", "p", "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  expect(run(dir, "standards", "--project", "p", "develop").stdout).toBe(`${own}\n`)
  expect(run(dir, "standards", "--project", "p", "engineering").stdout).toBe(`${join(dir, "standards", "sre.md")}\n`)
  expect(run(dir, "standards", "--project", "p", "document").stdout).toBe(`${join(dir, "standards", "sre.md")}\n`)
  expect(run(dir, "standards", "--project", "other", "document").stdout).toBe("")
})

test("a project sre.md shadowing the global opt-in sre.md stays off with an empty config.yaml until the switch is on", () => {
  const dir = home()
  const global = join(dir, "standards", "sre.md")
  const own = join(dir, "projects", "p", "standards", "sre.md")
  put(join(dir, "config.yaml"), "")
  put(global, "# global sre\n")
  put(own, "---\napplies_to: [develop]\n---\n# project sre\n")
  for (const phase of ["engineering", "develop", "document"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, "", ""])
  }
  const off = run(dir, "config", "--project", "p")
  expect([off.status, off.stdout, off.stderr]).toEqual([0, effective(), ""])
  put(join(dir, "projects", "p", "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  for (const [phase, stdout] of [
    ["engineering", `${global}\n`],
    ["develop", `${own}\n`],
    ["document", `${global}\n`],
  ] as const) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, stdout, ""])
  }
})

test("standards applies the defaults with no config.yaml: opt-in off, user on", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(join(g, "sre.md"), "x\n")
  put(join(g, "tdd.md"), "x\n")
  for (const [phase, stdout] of [
    ["engineering", `${join(g, "tdd.md")}\n`],
    ["develop", `${join(g, "tdd.md")}\n`],
    ["document", `${join(g, "tdd.md")}\n`],
  ] as const) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([res.status, res.stdout, res.stderr]).toEqual([0, stdout, ""])
  }
})

test("standards lists the enabled opt-in standards without frontmatter for every phase", () => {
  const dir = home()
  const g = join(dir, "standards")
  const names = ["core-principles.md", "quality.md", "sre.md", "web-development.md"]
  for (const name of names) put(join(g, name), `# ${name}\n`)
  put(
    join(dir, "config.yaml"),
    "standards:\n  core_principles:\n    enabled: true\n  sre:\n    enabled: true\n  web_development:\n    enabled: true\n  quality:\n    enabled: true\n",
  )
  const all = names.map((n) => `${join(g, n)}\n`).join("")
  for (const phase of ["engineering", "develop", "document"]) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, all, ""])
  }
})

test("standards lists an opt-in standard with applies_to: [develop] for develop only", () => {
  const dir = home()
  const sre = join(dir, "standards", "sre.md")
  put(sre, "---\napplies_to: [develop]\n---\n# sre\n")
  put(join(dir, "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  for (const [phase, stdout] of [
    ["engineering", ""],
    ["develop", `${sre}\n`],
    ["document", ""],
  ] as const) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, stdout, ""])
  }
})

test("standards replaces an enabled global sre.md by a project sre.md with applies_to: [develop] for develop only", () => {
  const dir = home()
  const global = join(dir, "standards", "sre.md")
  const own = join(dir, "projects", "p", "standards", "sre.md")
  put(global, "# global sre\n")
  put(own, "---\napplies_to: [develop]\n---\n# project sre\n")
  put(join(dir, "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  for (const [phase, stdout] of [
    ["engineering", `${global}\n`],
    ["develop", `${own}\n`],
    ["document", `${global}\n`],
  ] as const) {
    const res = run(dir, "standards", "--project", "p", phase)
    expect([phase, res.status, res.stdout, res.stderr]).toEqual([phase, 0, stdout, ""])
  }
})

test("standards exits 1 with config's message for invalid YAML in either config", () => {
  const dir = home()
  put(join(dir, "standards", "tdd.md"), "x\n")
  put(join(dir, "projects", "p", "config.yaml"), "standards:\n  sre: 1\n  sre: 2\n")
  const res = run(dir, "standards", "--project", "p", "engineering")
  expect([res.status, res.stdout, res.stderr]).toEqual([
    1,
    "",
    `theway: ${join("projects", "p", "config.yaml")}: invalid YAML: duplicated key in mapping at line 3, column 3\n`,
  ])
  put(join(dir, "config.yaml"), "a: [1\n")
  const bad = run(dir, "standards", "--project", "other", "develop")
  expect([bad.status, bad.stdout, bad.stderr]).toEqual([
    1,
    "",
    "theway: config.yaml: invalid YAML: while parsing a flow sequence, expected ',' or ']' at line 2, column 1\n",
  ])
})

/** The effective config `theway config` prints, from the defaults with `over` replacing leaves. */
function effective(over: Record<string, string> = {}, user: [string, boolean][] = []): string {
  const v = (key: string, d: string): string => over[key] ?? d
  return [
    "standards:",
    "  core_principles:",
    `    enabled: ${v("standards.core_principles.enabled", "false")}`,
    "  sre:",
    `    enabled: ${v("standards.sre.enabled", "false")}`,
    "  web_development:",
    `    enabled: ${v("standards.web_development.enabled", "false")}`,
    "  quality:",
    `    enabled: ${v("standards.quality.enabled", "false")}`,
    ...user.flatMap(([key, on]) => [`  ${key}:`, `    enabled: ${on}`]),
    "",
  ].join("\n")
}

test("config prints the global values, defaults for the keys it lacks, every key in schema order", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "# c\nstandards:\n  sre:\n    enabled: true\n")
  const res = run(dir, "config", "--project", "p")
  expect([res.status, res.stderr]).toEqual([0, ""])
  expect(res.stdout).toBe(effective({ "standards.sre.enabled": "true" }))
})

test("config warns about the retired workflow key as an unknown key, whatever its value, and keeps the defaults", () => {
  for (const text of [
    "workflow:\n  defaults: {}\n",
    "workflow:\n  defaults:\n    review:\n      rounds: 2\n  review_rounds: 2\n",
  ]) {
    const dir = home()
    put(join(dir, "config.yaml"), text)
    const res = run(dir, "config", "--project", "p")
    expect([res.status, res.stdout, res.stderr]).toEqual([
      0,
      effective(),
      "theway: warning: config.yaml: unknown key workflow; ignored\n",
    ])
  }
})

test("config warns about the removed engineering section and the retired engineering standards as unknown, and keeps the defaults", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "engineering:\n  review:\n    rounds: 2\n    model: sonnet\n")
  put(
    join(dir, "projects", "p", "config.yaml"),
    "standards:\n  tamm_framework:\n    enabled: true\n  spec_review:\n    enabled: true\n  spec_investigation:\n    enabled: false\n",
  )
  const res = run(dir, "config", "--project", "p")
  expect([res.status, res.stdout]).toEqual([0, effective()])
  expect(res.stderr).toBe(
    [
      "theway: warning: config.yaml: unknown key engineering; ignored",
      `theway: warning: ${join("projects", "p", "config.yaml")}: standards.tamm_framework has no standard file; ignored`,
      `theway: warning: ${join("projects", "p", "config.yaml")}: standards.spec_review has no standard file; ignored`,
      `theway: warning: ${join("projects", "p", "config.yaml")}: standards.spec_investigation has no standard file; ignored`,
      "",
    ].join("\n"),
  )
})

test("config ignores an unknown key once at its highest level, a section that is not a map, and a root that is not a map", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "changes:\n  a: 1\n  b: 2\nstandards: opus\n")
  put(join(dir, "projects", "p", "config.yaml"), "- standards\n")
  const res = run(dir, "config", "--project", "p")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(effective())
  expect(res.stderr).toBe(
    [
      "theway: warning: config.yaml: unknown key changes; ignored",
      "theway: warning: config.yaml: standards must be a map; ignored",
      `theway: warning: ${join("projects", "p", "config.yaml")}: not a map; ignored`,
      "",
    ].join("\n"),
  )
})

test("config takes an empty or comment-only file as contributing nothing", () => {
  for (const [global, project] of [
    ["", "# only a comment\n"],
    ["# only a comment\n", ""],
  ]) {
    const dir = home()
    put(join(dir, "config.yaml"), global as string)
    put(join(dir, "projects", "p", "config.yaml"), project as string)
    const res = run(dir, "config", "--project", "p")
    expect([res.status, res.stdout, res.stderr]).toEqual([0, effective(), ""])
  }
})

test("config exits 1 with nothing on stdout for an invalid project, a missing global file or invalid YAML", () => {
  const missing = home()
  const cases: [string, string, string][] = [
    [missing, "../x", `theway: invalid project '../x': ${PROJECT_REASON}\n`],
    [missing, "p", `theway: config.yaml not found in ${missing}; run theway install, then /reload-plugins\n`],
  ]
  const badGlobal = home()
  put(join(badGlobal, "config.yaml"), "a: [1\n")
  put(join(badGlobal, "projects", "p", "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  cases.push([
    badGlobal,
    "p",
    "theway: config.yaml: invalid YAML: while parsing a flow sequence, expected ',' or ']' at line 2, column 1\n",
  ])
  const badProject = home()
  put(join(badProject, "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
  put(join(badProject, "projects", "p", "config.yaml"), "standards:\n  sre: 1\n  sre: 2\n")
  cases.push([
    badProject,
    "p",
    `theway: ${join("projects", "p", "config.yaml")}: invalid YAML: duplicated key in mapping at line 3, column 3\n`,
  ])
  for (const [dir, project, stderr] of cases) {
    const res = run(dir, "config", "--project", project)
    expect([res.status, res.stdout, res.stderr]).toEqual([1, "", stderr])
  }
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "config exits 1 with nothing on stdout for a project file that cannot be read",
  () => {
    const dir = home()
    put(join(dir, "config.yaml"), "standards:\n  sre:\n    enabled: true\n")
    put(join(dir, "projects", "p", "config.yaml"), "standards:\n  sre:\n    enabled: false\n")
    chmodSync(join(dir, "projects", "p", "config.yaml"), 0o000)
    const res = run(dir, "config", "--project", "p")
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toMatch(
      new RegExp(`^theway: ${escapeRegExp(join("projects", "p", "config.yaml"))}: cannot be read: [^\\n]+\\n$`),
    )
  },
)

test("config prints only its own warning for a value yaml warns about", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "standards:\n  sre:\n    enabled: !foo false\n")
  const res = run(dir, "config", "--project", "p")
  expect([res.status, res.stdout, res.stderr]).toEqual([
    0,
    effective(),
    "theway: warning: config.yaml: standards.sre.enabled must be true or false; ignored\n",
  ])
})

test("config lists every switchable standard after the opt-in keys, with its effective value and its warnings", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(join(dir, ".shipped.json"), `${JSON.stringify({ "standards/shipped.md": "x" })}\n`)
  for (const name of ["interaction.md", "develop.md", "sre.md", "shipped.md", "tdd.default.md"]) {
    put(join(g, name), "x\n")
  }
  for (const name of ["zeta.md", "alpha.md", "tdd.md", "a-b.md", "a_b.md"]) put(join(g, name), "x\n")
  put(join(g, "bad.md"), "---\napplies_to: [review]\n---\n")
  put(join(dir, "projects", "p", "standards", "beta.md"), "x\n")
  put(
    join(dir, "config.yaml"),
    "standards:\n  zeta:\n    enabled: false\n  nofile:\n    enabled: true\n  develop:\n    enabled: true\n",
  )
  put(
    join(dir, "projects", "p", "config.yaml"),
    "standards:\n  tdd:\n    enabled: false\n  sre:\n    enabled: true\n  interaction:\n    enabled: false\n  missing:\n    enabled: false\n",
  )
  const res = run(dir, "config", "--project", "p")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(
    effective({ "standards.sre.enabled": "true" }, [
      ["a_b", true],
      ["alpha", true],
      ["bad", true],
      ["beta", true],
      ["tdd", false],
      ["zeta", false],
    ]),
  )
  expect(res.stderr).toBe(
    [
      "theway: warning: config.yaml: standards.nofile has no standard file; ignored",
      "theway: warning: config.yaml: standards.develop cannot be switched; ignored",
      `theway: warning: ${join("projects", "p", "config.yaml")}: standards.interaction cannot be switched; ignored`,
      `theway: warning: ${join("projects", "p", "config.yaml")}: standards.missing has no standard file; ignored`,
      "",
    ].join("\n"),
  )
  const other = run(dir, "config", "--project", "other")
  expect(other.status).toBe(0)
  expect(other.stdout).toBe(
    effective({}, [
      ["a_b", true],
      ["alpha", true],
      ["bad", true],
      ["tdd", true],
      ["zeta", false],
    ]),
  )
})

test("config reads a project named data, templates or standards from its own folder under projects/", () => {
  const dir = home()
  put(join(dir, "standards", "g.md"), "x\n")
  put(join(dir, "config.yaml"), "")
  for (const project of ["data", "templates", "standards"]) {
    put(join(dir, "projects", project, "standards", "own.md"), "x\n")
    put(
      join(dir, "projects", project, "config.yaml"),
      "standards:\n  g:\n    enabled: false\n  own:\n    enabled: false\n  gone:\n    enabled: true\n",
    )
    const res = run(dir, "config", "--project", project)
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(
      effective({}, [
        ["g", false],
        ["own", false],
      ]),
    )
    expect(res.stderr).toBe(
      `theway: warning: ${join("projects", project, "config.yaml")}: standards.gone has no standard file; ignored\n`,
    )
  }
})

test("a project file with a core name is a user standard that the project config switches", () => {
  const dir = home()
  const g = join(dir, "standards")
  for (const name of ["interaction.md", "develop.md"]) put(join(g, name), "x\n")
  const own = join(dir, "projects", "p", "standards", "develop.md")
  put(own, "---\napplies_to: [develop]\n---\n")
  put(join(dir, "config.yaml"), "")
  const on = run(dir, "config", "--project", "p")
  expect([on.status, on.stdout, on.stderr]).toEqual([0, effective({}, [["develop", true]]), ""])
  expect(run(dir, "standards", "--project", "p", "develop").stdout).toBe(`${own}\n`)
  put(join(dir, "projects", "p", "config.yaml"), "standards:\n  develop:\n    enabled: false\n")
  const off = run(dir, "config", "--project", "p")
  expect([off.status, off.stdout, off.stderr]).toEqual([0, effective({}, [["develop", false]]), ""])
  const res = run(dir, "standards", "--project", "p", "develop")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, "", ""])
  put(join(dir, "projects", "q", "config.yaml"), "standards:\n  develop:\n    enabled: false\n")
  const other = run(dir, "config", "--project", "q")
  expect([other.status, other.stdout, other.stderr]).toEqual([
    0,
    effective(),
    `theway: warning: ${join("projects", "q", "config.yaml")}: standards.develop cannot be switched; ignored\n`,
  ])
})

test("standards lists the global authority.md as a user standard unless .shipped.json lists it, never interaction.md and develop.md", () => {
  const dir = home()
  const g = join(dir, "standards")
  for (const name of ["interaction.md", "develop.md", "authority.md", "own.md"]) put(join(g, name), "x\n")
  put(join(dir, "config.yaml"), "")
  put(join(dir, ".shipped.json"), "{}\n")
  const own = run(dir, "standards", "--project", "p", "engineering")
  expect([own.status, own.stdout, own.stderr]).toEqual([0, `${join(g, "authority.md")}\n${join(g, "own.md")}\n`, ""])
  put(join(dir, ".shipped.json"), `${JSON.stringify({ "standards/authority.md": "x" })}\n`)
  const listed = run(dir, "standards", "--project", "p", "engineering")
  expect([listed.status, listed.stdout, listed.stderr]).toEqual([0, `${join(g, "own.md")}\n`, ""])
})

test("context engineering lists the global authority.md only when .shipped.json does not list it", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(join(g, "authority.md"), "# Authority\n")
  put(join(dir, "config.yaml"), "")
  put(join(dir, ".shipped.json"), "{}\n")
  const own = run(dir, "context", "--project", "p", "engineering")
  expect(own.status).toBe(0)
  expect(own.stdout).toContain(join(g, "authority.md"))
  put(join(dir, ".shipped.json"), `${JSON.stringify({ "standards/authority.md": "x" })}\n`)
  const res = run(dir, "context", "--project", "p", "engineering")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain("standards: []\n")
  expect(res.stdout).not.toContain("authority.md")
})

test("standards named like Object.prototype keys are listed and switched like any other", () => {
  const dir = home()
  const g = join(dir, "standards")
  const names = ["__proto__.md", "constructor.md", "toString.md"]
  for (const name of names) put(join(g, name), "x\n")
  put(join(dir, "config.yaml"), "")
  const on = run(dir, "config", "--project", "p")
  expect([on.status, on.stdout, on.stderr]).toEqual([
    0,
    effective({}, [
      ["__proto__", true],
      ["constructor", true],
      ["toString", true],
    ]),
    "",
  ])
  const all = run(dir, "standards", "--project", "p", "engineering")
  expect([all.status, all.stdout, all.stderr]).toEqual([0, names.map((n) => `${join(g, n)}\n`).join(""), ""])
  put(join(dir, "config.yaml"), "standards:\n  __proto__:\n    enabled: false\n")
  const off = run(dir, "config", "--project", "p")
  expect([off.status, off.stdout, off.stderr]).toEqual([
    0,
    effective({}, [
      ["__proto__", false],
      ["constructor", true],
      ["toString", true],
    ]),
    "",
  ])
  const res = run(dir, "standards", "--project", "p", "engineering")
  expect([res.status, res.stdout, res.stderr]).toEqual([
    0,
    `${join(g, "constructor.md")}\n${join(g, "toString.md")}\n`,
    "",
  ])
})

test("a user standard sharing an opt-in key defaults to false with it", () => {
  const dir = home()
  const g = join(dir, "standards")
  put(join(g, "web-development.md"), "x\n")
  const own = join(g, "web_development.md")
  put(own, "x\n")
  put(join(dir, "config.yaml"), "")
  const res = run(dir, "config", "--project", "p")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, effective(), ""])
  expect(run(dir, "standards", "--project", "p", "engineering").stdout).toBe("")
  put(join(dir, "config.yaml"), "standards:\n  web_development:\n    enabled: true\n")
  expect(run(dir, "standards", "--project", "p", "engineering").stdout).toBe(
    `${join(g, "web-development.md")}\n${own}\n`,
  )
})

test("context prints home, project, project_dir, change_dir, standards and config in that order, matching path, project, standards and config", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "standards:\n  sre:\n    enabled: false\n")
  put(join(dir, "standards", "tdd.md"), "# tdd\n")
  const res = run(dir, "context", "--project", "p", "develop", "add-x")
  expect(res.status).toBe(0)
  const doc = Bun.YAML.parse(res.stdout) as Record<string, unknown>
  expect(Object.keys(doc)).toEqual(["home", "project", "project_dir", "change_dir", "standards", "config"])
  expect(doc.home).toBe(run(dir, "path").stdout.trim())
  expect(`key: ${doc.project}\ndir: ${doc.project_dir}\n`).toBe(run(dir, "project", "--project", "p").stdout)
  expect(doc.project_dir).toBe(join(dir, "projects", "p"))
  expect(doc.change_dir).toBe(run(dir, "path", "--project", "p", "add-x").stdout.trim())
  expect(doc.standards).toEqual(
    run(dir, "standards", "--project", "p", "develop")
      .stdout.split("\n")
      .filter((l) => l !== ""),
  )
  expect(doc.standards).toEqual([join(dir, "standards", "tdd.md")])
  expect(doc.config).toEqual(Bun.YAML.parse(run(dir, "config", "--project", "p").stdout))
})

test("context has no change_dir without a change id and prints standards: [] when none apply", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "")
  put(join(dir, "standards", "tdd.md"), "---\napplies_to: [develop]\n---\n# tdd\n")
  const res = run(dir, "context", "--project", "p", "document")
  expect(res.status).toBe(0)
  expect(res.stdout).toStartWith(
    `home: ${dir}\nproject: p\nproject_dir: ${join(dir, "projects", "p")}\nstandards: []\nconfig:\n`,
  )
  expect(Object.keys(Bun.YAML.parse(res.stdout) as object)).toEqual([
    "home",
    "project",
    "project_dir",
    "standards",
    "config",
  ])
})

test("context writes config's warnings once and exits 1 on the missing config, an invalid project, phase or change id", () => {
  const dir = home()
  const missing = run(dir, "context", "--project", "p", "engineering")
  expect(missing.status).toBe(1)
  expect(missing.stdout).toBe("")
  expect(missing.stderr).toBe(`theway: config.yaml not found in ${dir}; run theway install, then /reload-plugins\n`)
  put(join(dir, "config.yaml"), "bogus: 1\n")
  const warned = run(dir, "context", "--project", "p", "engineering")
  expect(warned.status).toBe(0)
  expect(warned.stderr).toBe("theway: warning: config.yaml: unknown key bogus; ignored\n")
  for (const [args, line] of [
    [["--project", "Bad/p", "develop"], "theway: invalid project 'Bad/p': "],
    [["--project", "Bad/p", "deploy"], "theway: invalid project 'Bad/p': "],
    [["--project", "p", "deploy"], "theway: invalid phase 'deploy': must be engineering, develop or document\n"],
    [["--project", "p", "deploy", "Add_X"], "theway: invalid phase 'deploy': "],
    [["--project", "p", "develop", "Add_X"], "theway: invalid change id 'Add_X': "],
  ] as const) {
    const res = run(dir, "context", ...args)
    expect(res.status).toBe(1)
    expect(res.stdout).toBe("")
    expect(res.stderr).toStartWith(line)
  }
})

test("authority prints a listed authority.md whole, else authority.default.md, else exits 1", () => {
  const dir = home()
  const kept = join(dir, "standards", "authority.md")
  const shipped = join(dir, "standards", "authority.default.md")
  const advice = "; run theway install, then /reload-plugins\n"
  const missing = `theway: no ${kept}${advice}`
  const missingDefault = `theway: no ${shipped}${advice}`
  put(join(dir, ".shipped.json"), `${JSON.stringify({ "standards/authority.md": "x" })}\n`)
  const none = run(dir, "authority")
  expect([none.status, none.stdout, none.stderr]).toEqual([1, "", missing])
  put(shipped, "# Authority\n\n- shipped\n")
  expect(run(dir, "authority").stdout).toBe("# Authority\n\n- shipped\n")
  put(kept, "# Authority\n\n- kept\n\n## More\n\n- two\n\n\n")
  const res = run(dir, "authority")
  expect([res.status, res.stdout, res.stderr]).toEqual([0, "# Authority\n\n- kept\n\n## More\n\n- two\n", ""])
  put(kept, "- last")
  expect(run(dir, "authority").stdout).toBe("- last\n")
  put(kept, "  \n\n")
  expect(run(dir, "authority").stdout).toBe("# Authority\n\n- shipped\n")
  rmSync(shipped)
  const blank = run(dir, "authority")
  expect([blank.status, blank.stdout, blank.stderr]).toEqual([1, "", missing])

  put(kept, "---\napplies_to: [engineering]\n---\n# My own rules\n")
  put(shipped, "# Authority\n\n- shipped\n")
  for (const manifest of ["{}\n", null]) {
    if (manifest === null) rmSync(join(dir, ".shipped.json"))
    else put(join(dir, ".shipped.json"), manifest)
    expect(run(dir, "authority").stdout).toBe("# Authority\n\n- shipped\n")
  }
  rmSync(shipped)
  const notListed = run(dir, "authority")
  expect([notListed.status, notListed.stdout, notListed.stderr]).toEqual([1, "", missingDefault])
})

test("next-id continues after the highest active or archived ordinal of the exact series", () => {
  const dir = home()
  expect(run(dir, "next-id", "--project", "p", "add-thing").stdout).toBe("add-thing-01\n")
  const changes = join(dir, "projects", "p", "changes")
  mkdirSync(join(changes, "add-thing-01"), { recursive: true })
  mkdirSync(join(changes, "archive", "2026-01-01-add-thing-03"), { recursive: true })
  mkdirSync(join(changes, "add-other-thing-09"), { recursive: true })
  mkdirSync(join(changes, "archive", "2026-01-01-add-other-thing-08"), { recursive: true })
  put(join(changes, "add-thing-12"), "a file, not a member\n")
  const res = run(dir, "next-id", "--project", "p", "add-thing", "--count", "2")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe("add-thing-04\nadd-thing-05\n")
  expect(run(dir, "next-id", "--project", "p", "add-thing-07").stdout).toBe("add-thing-04\n")
  expect(run(dir, "next-id", "--project", "p", "add-thing", "--count", "3").stdout).toBe(
    "add-thing-04\nadd-thing-05\nadd-thing-06\n",
  )
})

test("next-id exits 1 on an invalid series id, a bad --count and past -99", () => {
  const dir = home()
  const bad = run(dir, "next-id", "--project", "p", "Add-thing")
  expect(bad.status).toBe(1)
  expect(bad.stdout).toBe("")
  expect(bad.stderr).toBe(
    "theway: invalid change id 'Add-thing': uppercase letters are not allowed; use lowercase kebab-case\n",
  )
  const ordinal = run(dir, "next-id", "--project", "p", "add-thing-01-02")
  expect(ordinal.status).toBe(1)
  expect(ordinal.stderr).toBe(
    "theway: invalid change id 'add-thing-01': ends in a number (-01); a series id cannot end in a number\n",
  )
  const number = run(dir, "next-id", "--project", "p", "add-thing-7")
  expect(number.status).toBe(1)
  expect(number.stderr).toBe(
    "theway: invalid change id 'add-thing-7': ends in a number (-7); a series id cannot end in a number\n",
  )
  const twoDigits = run(dir, "next-id", "--project", "p", "add-thing-42-05")
  expect(twoDigits.stderr).toBe(
    "theway: invalid change id 'add-thing-42': ends in a number (-42); a series id cannot end in a number\n",
  )
  for (const res of [bad, ordinal, number, twoDigits]) expect(res.stderr).not.toContain("--series")
  expect(run(dir, "next-id", "--project", "Bad/p", "add-thing").stderr).toStartWith("theway: invalid project 'Bad/p': ")
  for (const count of ["0", "-1", "1.5", "x"]) {
    const res = run(dir, "next-id", "--project", "p", "add-thing", "--count", count)
    expect(res.status).toBe(1)
    expect(res.stderr).toContain("must be a positive integer")
  }
  mkdirSync(join(dir, "projects", "p", "changes", "add-thing-98"), { recursive: true })
  expect(run(dir, "next-id", "--project", "p", "add-thing").stdout).toBe("add-thing-99\n")
  const past = run(dir, "next-id", "--project", "p", "add-thing", "--count", "2")
  expect(past.status).toBe(1)
  expect(past.stdout).toBe("")
  expect(past.stderr).toBe("theway: series add-thing would go past -99\n")
})

test("commits.md and git-host.md are never standards of theway context from either folder, and cannot be switched", () => {
  const dir = home()
  put(join(dir, "config.yaml"), "standards:\n  commits:\n    enabled: true\n  git_host:\n    enabled: false\n")
  put(join(dir, ".shipped.json"), "{}\n")
  for (const f of ["commits.md", "git-host.md", "mine.md"]) {
    put(join(dir, "standards", f), "# x\n")
    put(join(dir, "projects", "p", "standards", f), "# x\n")
  }
  for (const phase of ["engineering", "develop", "document"]) {
    const res = run(dir, "context", "--project", "p", phase)
    expect(res.status).toBe(0)
    expect(res.stdout).not.toContain("commits.md")
    expect(res.stdout).not.toContain("git-host.md")
    expect(res.stdout).toContain(join(dir, "projects", "p", "standards", "mine.md"))
  }
  const config = run(dir, "config", "--project", "p")
  expect(config.stdout).not.toMatch(/commits|git_host/)
  expect(config.stderr).toBe(
    [
      "theway: warning: config.yaml: standards.commits cannot be switched; ignored",
      "theway: warning: config.yaml: standards.git_host cannot be switched; ignored",
      "",
    ].join("\n"),
  )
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
  for (const args of [["project"], ["list"], ["path", "add-x"], ["context", "develop", "Add_X"]]) {
    const res = runIn(cwd, dir, ...args)
    expect([res.status, res.stdout, res.stderr]).toEqual([
      1,
      "",
      `theway: project key for ${cwd} is longer than 200 characters; pass --project <key>\n`,
    ])
  }
  const given = runIn(cwd, dir, "project", "--project", "abc-1")
  expect(given.stdout).toBe(`key: abc-1\ndir: ${join(dir, "projects", "abc-1")}\n`)
})

test("list, path and archive without --project use the derived key's folder under projects/", () => {
  const dir = home()
  const cwd = physical(home())
  git(cwd, "init", "-q")
  const key = keyFor(cwd)
  put(join(dir, "projects", key, "changes", "add-x", "change.yaml"), changeYaml([true]))
  expect(runIn(cwd, dir, "list").stdout).toStartWith(`theway changes — ${key}\n\nActive changes\n\n  add-x `)
  expect(runIn(cwd, dir, "path", "add-x").stdout).toBe(`${join(dir, "projects", key, "changes", "add-x")}\n`)
  const res = runIn(cwd, dir, "archive", "add-x")
  expect(res.status).toBe(0)
  expect(res.stdout).toStartWith(`Archived: ${join(dir, "projects", key, "changes", "archive")}${sep}`)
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
  for (const args of [["project"], ["list"], ["context", "engineering"]]) runIn(first, dir, ...args)
  expect(existsSync(folder)).toBe(false)
  mkdirSync(join(folder, "changes"), { recursive: true })
  expect(runIn(first, dir, "list").status).toBe(0)
  expect(readFileSync(join(folder, "root"), "utf-8")).toBe(`${first}\n`)
  const refused = runIn(second, dir, "list")
  expect([refused.status, refused.stdout, refused.stderr]).toEqual([
    1,
    "",
    `theway: project key ${key} is used by ${first}; pass --project <key> to use another key for ${second}\n`,
  ])
  expect(runIn(second, dir, "list", "--project", key).status).toBe(0)
  mkdirSync(join(dir, "projects", "other", "changes"), { recursive: true })
  expect(runIn(second, dir, "list", "--project", "other").status).toBe(0)
  expect(existsSync(join(dir, "projects", "other", "root"))).toBe(false)
})

// ---- theway.workflow/v1beta1 ----

const FIXTURE_HOME = join(import.meta.dirname, "..", "plugin", "home")

/** A home whose `workflows/` and `prompts/` are copies of the shipped ones in `plugin/home/`. */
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
  expect(Object.keys(doc)).toEqual(["name", "file", "uses", "resolved", "runs_on", "inputs", "steps"])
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
  for (const args of [["agents", "--input", "nope=1"], ["agents", "--input", "change=Bad ID"], ["missing"]]) {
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

test("v1beta1: --input refuses an invalid change ID and an undeclared input", () => {
  const dir = fixtureHome()
  const bad = v1beta1(dir, "agents", "--input", "change=Bad_ID")
  expect(bad.status).toBe(1)
  expect(bad.stderr.startsWith("theway: --input change:")).toBe(true)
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

test("workflow with no name resolves the one workflow that sets default: true, the shipped develop", () => {
  const dir = fixtureHome()
  const res = v1beta1(dir)
  expect([res.status, res.stderr]).toEqual([0, ""])
  expect((JSON.parse(res.stdout) as { name: string }).name).toBe("develop")
  const given = v1beta1(dir, "--input", "change=add-foo")
  expect([given.status, given.stderr]).toEqual([0, ""])
  expect(given.stdout).toBe(v1beta1(dir, "develop", "--input", "change=add-foo").stdout)
  const own = join(dir, "projects", "p", "workflows", "develop.yaml")
  put(own, readFileSync(join(dir, "workflows", "develop.yaml"), "utf-8").replace("default: true\n", ""))
  const none = v1beta1(dir)
  expect([none.status, none.stdout, none.stderr]).toEqual([1, "", "theway: no workflow sets default: true\n"])
})

test("workflow with no name exits 1 naming both files when two workflows set default: true", () => {
  const dir = fixtureHome()
  const agents = join(dir, "workflows", "agents.yaml")
  put(agents, readFileSync(agents, "utf-8").replace("inputs:\n", "default: true\ninputs:\n"))
  const res = v1beta1(dir)
  expect([res.status, res.stdout, res.stderr]).toEqual([
    1,
    "",
    "theway: workflows/agents.yaml and workflows/develop.yaml both set default: true\n",
  ])
  rmSync(agents)
  put(
    join(dir, "projects", "p", "workflows", "mine.yaml"),
    readFileSync(join(dir, "workflows", "develop.yaml"), "utf-8"),
  )
  const own = v1beta1(dir)
  expect([own.status, own.stdout, own.stderr]).toEqual([
    1,
    "",
    "theway: workflows/develop.yaml and projects/p/workflows/mine.yaml both set default: true\n",
  ])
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

test("workflow with no name names the v1 files when no v1beta1 workflow sets default: true, and never takes a v1 file as the default", () => {
  const dir = fixtureHome()
  const develop = join(dir, "workflows", "develop.yaml")
  // A kept v1 develop.yaml, with the v1beta1 text beside it as develop.default.yaml.
  put(join(dir, "workflows", "develop.default.yaml"), readFileSync(develop, "utf-8"))
  put(develop, "version: theway.workflow/v1\ndescription: Old develop\nsteps:\n  - implement:\n")
  const none = v1beta1(dir)
  expect([none.status, none.stdout, none.stderr]).toEqual([
    1,
    "",
    "theway: workflows/develop.yaml: theway.workflow/v1 is no longer read: rewrite it as theway.workflow/v1beta1\n",
  ])
  // A v1 file with default: true is not a default: the v1beta1 one still runs, with no "both set" error.
  put(
    join(dir, "workflows", "old.yaml"),
    "version: theway.workflow/v1\ndefault: true\ndescription: Old\nsteps:\n  - implement:\n",
  )
  put(join(dir, "workflows", "mine.yaml"), readFileSync(join(dir, "workflows", "develop.default.yaml"), "utf-8"))
  const one = v1beta1(dir)
  expect([one.status, one.stderr]).toEqual([0, ""])
  expect((JSON.parse(one.stdout) as { name: string }).name).toBe("mine")
})

test("steps is no longer a command", () => {
  const res = run(home(), "steps")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe("error: unknown command 'steps'\n")
})

const T_HEAD = `version: theway.workflow/v1beta1
description: t
inputs:
  change: {description: c, required: true, type: change}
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

test("v1beta1: the default of a change input must be a valid change ID", () => {
  const dir = fixtureHome()
  const head = T_HEAD.replace(
    "{description: c, required: true, type: change}",
    "{description: c, default: Bad_ID, type: change}",
  )
  const res = tWorkflow(dir, `${head}steps:\n${OPEN_PR}`)
  expect([res.status, res.stdout]).toEqual([1, ""])
  expect(res.stderr).toBe(
    "theway: workflows/t.yaml: inputs.change: default must be lowercase letters and digits in words separated by single hyphens\n",
  )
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
  expect(Object.keys(input ?? {})).toEqual(["description", "required", "default", "type", "pattern", "each", "value"])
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
  const c = "  c: {description: c, type: change, default: add-thing}\n"
  const change = inputsWorkflow(dir, c, "--input", "c=", "--compact")
  expect([change.status, change.stderr]).toEqual([0, ""])
  expect((JSON.parse(change.stdout) as V1beta1Doc).inputs.c?.value).toBe("add-thing")
  // With no default, the value is empty and no rule checks it.
  const bare = "  b: {description: b, type: change}\n  p: {description: p, pattern: '^v$'}\n"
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
    [
      "  x: {description: x, each: true}\n  c: {description: c, type: change}\n",
      "inputs.x: each is refused beside the type: change input c",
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
    "  c: {description: c, type: change, each: true, default: add-foo, pattern: '^add-'}\n  x: {description: x, default: v1, pattern: '^v'}\n",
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
  "v1beta1: finding the default workflow locks nothing",
  () => {
    const { dir, fx, check } = firstUse()
    try {
      const repo = fx.repo("acme", "tools")
      repo.commit("one", { "prompts/tag.md": TAG_PROMPT })
      repo.git("tag", "v1")
      put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}`)
      // The default workflow is found among every workflow file, t.yaml included, and is the only one checked for a run.
      const byDefault = check("--compact")
      expect([byDefault.status, byDefault.stderr]).toEqual([0, ""])
      expect((JSON.parse(byDefault.stdout) as { name: string }).name).toBe("develop")
      expect([existsSync(join(dir, "lock.yaml")), existsSync(join(dir, "cache"))]).toEqual([false, false])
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
  "v1beta1: a pointer resolves as its target with its presets, --input wins, and it runs as the default",
  () => {
    const { dir } = lockedReleaseHome()
    put(join(dir, "workflows", "rel.yaml"), `${POINTER}default: true\nwith:\n  channel: stable\n`)
    // The shipped develop workflow sets default too: only the pointer may.
    rmSync(join(dir, "workflows", "develop.yaml"))
    const res = v1beta1(dir, "--input", "version=v2", "--compact")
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
      default: boolean
    }
    expect([over.inputs.channel?.value, over.description, over.default]).toEqual(["beta", "Release", true])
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
        "invalid workflow 'acme/tools/workflows/release.md@v1': must be a workflow name or <owner>/<repo>/<path>.yaml@<ref>",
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
        [`${rel}: uses: must be <owner>/<repo>/<path>.yaml@<ref>`],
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

test("v1beta1: a workflow that reads no folder prints no warning, nor does the default lookup", () => {
  const { dir } = folderHome()
  // Another workflow of the home reads the folder: neither the named nor the default workflow prints its warning.
  put(join(dir, "workflows", "t.yaml"), `${REMOTE_HEAD}${REMOTE_STEP}`)
  for (const args of [["agents"], [], ["--input", "change=add-foo"]]) {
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
