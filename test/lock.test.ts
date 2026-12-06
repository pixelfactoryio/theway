import { afterEach, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { parse } from "yaml"
import { type Fixtures, fixtures, physical, put, type Ran, runAsync, slowGitDir, THEWAY_BIN, until } from "./helpers"

/** Each test's git work can be slow on Windows. */
const SLOW = 60_000

const cleanups: (() => void)[] = []

afterEach(() => {
  for (const c of cleanups.splice(0)) c()
})

/** A fresh temporary home and fixture base. */
function setup(): { home: string; fx: Fixtures } {
  const home = mkdtempSync(join(tmpdir(), "theway-lock-"))
  const fx = fixtures()
  cleanups.push(() => {
    rmSync(home, { recursive: true, force: true })
    fx.remove()
  })
  return { home, fx }
}

type Result = { status: number | null; stdout: string; stderr: string }

/** Runs the binary in the fixture environment of `home`, with `config` as further git config. */
function run(fx: Fixtures, home: string, args: string[], config: Record<string, string> = {}): Result {
  const res = spawnSync(THEWAY_BIN, args, { cwd: home, encoding: "utf-8", env: fx.env(home, config) })
  return { status: res.status, stdout: res.stdout.replace(/\r\n/g, "\n"), stderr: res.stderr.replace(/\r\n/g, "\n") }
}

const lockFile = (home: string): string => join(home, "lock.yaml")
const readLock = (home: string): string => readFileSync(lockFile(home), "utf-8")
const cacheOf = (home: string, owner: string, repo: string, sha: string): string =>
  join(home, "cache", owner, repo, sha)

/** The lock file theway writes for `entries`, sorted by key. */
function lockText(entries: Record<string, string>): string {
  const keys = Object.keys(entries).sort()
  if (keys.length === 0) return "version: theway.lock/v1beta1\nrepositories: {}\n"
  return `version: theway.lock/v1beta1\nrepositories:\n${keys.map((k) => `  ${k}:\n    sha: ${entries[k]}\n`).join("")}`
}

/** Every file under `dir`, relative with `/`, and its text. */
function tree(dir: string, prefix = ""): Record<string, string> {
  const out: Record<string, string> = {}
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    const rel = prefix === "" ? name : `${prefix}/${name}`
    if (lstatSync(path).isDirectory()) Object.assign(out, tree(path, rel))
    else out[rel] = readFileSync(path, "utf-8")
  }
  return out
}

/** The names under `<home>/cache` that start with `.tmp-`. */
const tmpLeft = (home: string): string[] =>
  existsSync(join(home, "cache")) ? readdirSync(join(home, "cache")).filter((n) => n.startsWith(".tmp-")) : []

/** The names under `<home>/cache`, sorted: a listing has no set order. */
const cacheNames = (home: string): string[] => readdirSync(join(home, "cache")).sort()

/** `acme/tools` with an annotated tag v1 on its first commit, and main one commit further. */
function acmeTools(fx: Fixtures) {
  const r = fx.repo("acme", "tools")
  const first = r.commit("one", { "prompts/review.md": "review v1\n", "workflows/old.yaml": "old\n" })
  r.git("tag", "-a", "v1", "-m", "v1")
  return { r, first }
}

test(
  "lock writes the entry and the commit's files without .git, and prints the locked line",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const res = run(fx, home, ["lock", "acme/tools@v1"])
    expect(res).toEqual({ status: 0, stdout: `acme/tools@v1: locked to ${first}\n`, stderr: "" })
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": first }))
    const dir = cacheOf(home, "acme", "tools", first)
    expect(tree(dir)).toEqual({ "prompts/review.md": "review v1\n", "workflows/old.yaml": "old\n" })
    expect(existsSync(join(dir, ".git"))).toBe(false)
    expect(cacheNames(home)).toEqual([".lock", "acme"])
  },
  SLOW,
)

test(
  "lock picks the commit of an annotated tag, a lightweight tag, a branch, a tag over a branch, and a bare SHA",
  () => {
    const { home, fx } = setup()
    const r = fx.repo("acme", "tools")
    const a = r.commit("a", { "a.md": "a\n" })
    r.git("tag", "-a", "annotated", "-m", "annotated")
    const b = r.commit("b", { "b.md": "b\n" })
    r.git("tag", "light")
    r.git("branch", "feature")
    const c = r.commit("c", { "c.md": "c\n" })
    r.git("tag", "-a", "same", "-m", "same", a)
    r.git("branch", "same", c)
    const hidden = r.commit("hidden", { "d.md": "d\n" })
    r.git("reset", "-q", "--hard", c)
    const cases: [string, string][] = [
      ["acme/tools@annotated", a],
      ["acme/tools@light", b],
      ["acme/tools@feature", b],
      ["acme/tools@main", c],
      ["acme/tools@same", a],
      [`acme/tools@${hidden}`, hidden],
    ]
    for (const [key, sha] of cases) {
      expect(run(fx, home, ["lock", key])).toEqual({ status: 0, stdout: `${key}: locked to ${sha}\n`, stderr: "" })
    }
    expect(readLock(home)).toBe(lockText(Object.fromEntries(cases)))
    expect(tree(cacheOf(home, "acme", "tools", hidden))).toEqual({
      "a.md": "a\n",
      "b.md": "b\n",
      "c.md": "c\n",
      "d.md": "d\n",
    })
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test(
  "lock without --update never moves an entry: already locked, or restored from the locked SHA",
  () => {
    const { home, fx } = setup()
    const { r, first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1"])
    const second = r.commit("two", { "prompts/review.md": "review v2\n" })
    r.git("tag", "-f", "-a", "v1", "-m", "v1 moved")
    expect(run(fx, home, ["lock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: already locked to ${first}\n`,
      stderr: "",
    })
    rmSync(cacheOf(home, "acme", "tools", first), { recursive: true })
    expect(run(fx, home, ["lock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: restored ${first}\n`,
      stderr: "",
    })
    expect(tree(cacheOf(home, "acme", "tools", first))["prompts/review.md"]).toBe("review v1\n")
    expect(existsSync(cacheOf(home, "acme", "tools", second))).toBe(false)
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": first }))
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test(
  "lock --update: already at, restored, and a moved tag with its file list",
  () => {
    const { home, fx } = setup()
    const { r, first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1"])
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: already at ${first}\n`,
      stderr: "",
    })
    rmSync(cacheOf(home, "acme", "tools", first), { recursive: true })
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: restored ${first}\n`,
      stderr: "",
    })
    const second = r.commit("two", {
      "prompts/review.md": "review v2\n",
      "prompts/new.md": "new\n",
      "workflows/old.yaml": null,
    })
    r.git("tag", "-f", "-a", "v1", "-m", "v1 moved")
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout:
        `acme/tools@v1: ${first} -> ${second}\n` +
        "  added    prompts/new.md\n" +
        "  changed  prompts/review.md\n" +
        "  removed  workflows/old.yaml\n",
      stderr: "",
    })
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": second }))
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(false)
    expect(existsSync(cacheOf(home, "acme", "tools", second))).toBe(true)
    const third = r.commit("same tree", {})
    r.git("tag", "-f", "-a", "v1", "-m", "v1 again")
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: ${second} -> ${third}\n  no file changed\n`,
      stderr: "",
    })
    rmSync(cacheOf(home, "acme", "tools", third), { recursive: true })
    const fourth = r.commit("four", { "x.md": "x\n" })
    r.git("tag", "-f", "-a", "v1", "-m", "v1 four")
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: ${third} -> ${fourth}\n  no file list: ${third} is not in the cache\n`,
      stderr: "",
    })
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test(
  "lock --update keeps the old folder another entry names, owner and repository compared ignoring case",
  () => {
    const { home, fx } = setup()
    const { r, first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1"])
    writeFileSync(lockFile(home), lockText({ "acme/tools@v1": first, "ACME/Tools@pin": first }))
    const second = r.commit("two", { "prompts/review.md": "review v2\n" })
    r.git("tag", "-f", "-a", "v1", "-m", "v1 moved")
    const res = run(fx, home, ["lock", "--update", "acme/tools@v1"])
    expect([res.status, res.stderr]).toEqual([0, ""])
    expect(res.stdout).toStartWith(`acme/tools@v1: ${first} -> ${second}\n`)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": second, "ACME/Tools@pin": first }))
  },
  SLOW,
)

test(
  "lock with no ref lists the entries as cached or missing, and --update with no ref updates every entry",
  () => {
    const { home, fx } = setup()
    expect(run(fx, home, ["lock"])).toEqual({ status: 0, stdout: "No repository is locked.\n", stderr: "" })
    expect(run(fx, home, ["lock", "--update"])).toEqual({
      status: 0,
      stdout: "No repository is locked.\n",
      stderr: "",
    })
    const { r, first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1", "acme/tools@main"])
    rmSync(cacheOf(home, "acme", "tools", first), { recursive: true })
    writeFileSync(lockFile(home), lockText({ "acme/tools@v1": first, "acme/tools@main": first }))
    expect(run(fx, home, ["lock"])).toEqual({
      status: 0,
      stdout: `acme/tools@main  ${first}  missing\nacme/tools@v1  ${first}  missing\n`,
      stderr: "",
    })
    const second = r.commit("two", { "prompts/review.md": "review v2\n" })
    expect(run(fx, home, ["lock", "--update"])).toEqual({
      status: 0,
      stdout:
        `acme/tools@main: ${first} -> ${second}\n  no file list: ${first} is not in the cache\n` +
        `acme/tools@v1: restored ${first}\n`,
      stderr: "",
    })
    expect(run(fx, home, ["lock"])).toEqual({
      status: 0,
      stdout: `acme/tools@main  ${second}  cached\nacme/tools@v1  ${first}  cached\n`,
      stderr: "",
    })
  },
  SLOW,
)

test(
  "unlock removes the entry, the folder nothing else names and its empty parents, and keeps a named folder",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1", "acme/tools@main"])
    expect(run(fx, home, ["unlock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: "acme/tools@v1: unlocked\n",
      stderr: "",
    })
    expect(readLock(home)).toBe(lockText({ "acme/tools@main": first }))
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    writeFileSync(lockFile(home), lockText({ "acme/tools@main": first, "Acme/TOOLS@pin": first }))
    expect(run(fx, home, ["unlock", "acme/tools@main"]).status).toBe(0)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    writeFileSync(lockFile(home), lockText({ "acme/tools@main": first }))
    expect(run(fx, home, ["unlock", "acme/tools@main"])).toEqual({
      status: 0,
      stdout: "acme/tools@main: unlocked\n",
      stderr: "",
    })
    expect(readLock(home)).toBe(lockText({}))
    expect(cacheNames(home)).toEqual([".lock"])
  },
  SLOW,
)

test(
  "unlock checks every argument before it changes anything",
  () => {
    const { home, fx } = setup()
    const first = "a".repeat(40)
    const text = lockText({ "acme/tools@v1": first })
    put(lockFile(home), text)
    mkdirSync(cacheOf(home, "acme", "tools", first), { recursive: true })
    expect(run(fx, home, ["unlock", "acme/tools@v1", "acme/tools@v2"])).toEqual({
      status: 1,
      stdout: "",
      stderr: "theway: acme/tools@v2 is not locked\n",
    })
    expect(run(fx, home, ["unlock", "acme/tools@v1", "acme"])).toEqual({
      status: 1,
      stdout: "",
      stderr: "theway: invalid repository 'acme': must be <owner>/<repo>@<ref>\n",
    })
    expect(readLock(home)).toBe(text)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
  },
  SLOW,
)

test(
  "each error line of lock, with exit 1, and the lock file as it was before the failing ref",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const url = "https://github.com/acme/tools"
    expect(run(fx, home, ["lock", "acme/tools@v1", "acme/tools"])).toEqual({
      status: 1,
      stdout: "",
      stderr: "theway: invalid repository 'acme/tools': must be <owner>/<repo>@<ref>\n",
    })
    expect(existsSync(lockFile(home))).toBe(false)

    expect(run(fx, home, ["lock", "acme/tools@v1", "acme/tools@nope", "acme/tools@main"])).toEqual({
      status: 1,
      stdout: `acme/tools@v1: locked to ${first}\n`,
      stderr: `theway: acme/tools@nope: ${url} has no tag or branch nope\n`,
    })
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": first }))

    const missing = run(fx, home, ["lock", "acme/nope@v1"])
    expect([missing.status, missing.stdout]).toEqual([1, ""])
    const lines = missing.stderr.trimEnd().split("\n")
    expect(lines[0]).toBe("theway: acme/nope@v1: cannot read https://github.com/acme/nope")
    expect(lines.length).toBeGreaterThan(1)

    const absent = "0123456789abcdef0123456789abcdef01234567"
    const fetch = run(fx, home, ["lock", `acme/tools@${absent}`])
    expect([fetch.status, fetch.stdout]).toEqual([1, ""])
    const fetchLines = fetch.stderr.trimEnd().split("\n")
    expect(fetchLines[0]).toBe(`theway: acme/tools@${absent}: cannot fetch ${absent} from ${url}`)
    expect(fetchLines.length).toBeGreaterThan(1)

    const emptyPath = mkdtempSync(join(tmpdir(), "theway-nopath-"))
    cleanups.push(() => rmSync(emptyPath, { recursive: true, force: true }))
    const env = fx.env(home)
    for (const k of Object.keys(env)) if (k.toUpperCase() === "PATH") delete env[k]
    env.PATH = emptyPath
    const noGit = spawnSync(THEWAY_BIN, ["lock", "acme/tools@main"], { cwd: home, encoding: "utf-8", env })
    expect([noGit.status, noGit.stdout]).toEqual([1, ""])
    expect(noGit.stderr).toMatch(/^theway: cannot run git: .+; theway lock needs git on the PATH\r?\n$/)

    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": first }))
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test(
  "each lock file line stops lock and unlock and changes nothing",
  () => {
    const { home, fx } = setup()
    const sha = "a".repeat(40)
    const cases: [string, string[]][] = [
      [
        "version: [\n",
        ["lock.yaml: invalid YAML: while parsing a node, did not find expected node content at line 2, column 1"],
      ],
      [
        "version: theway.lock/v1\nextra: 1\nrepositories: []\n",
        [
          "lock.yaml: version: must be theway.lock/v1beta1",
          "lock.yaml: extra: unknown key",
          "lock.yaml: repositories: must be a map of <owner>/<repo>@<ref> to its commit",
        ],
      ],
      [
        `version: theway.lock/v1beta1\nrepositories:\n  acme: {sha: ${sha}}\n  a/b@x: 1\n  a/c@x: {sha: ${sha}, path: p}\n  a/d@x: {sha: ABC}\n  a/e@x: {path: relative}\n`,
        [
          "lock.yaml: repositories.acme: must be <owner>/<repo>@<ref>",
          "lock.yaml: repositories.a/b@x: needs sha or path",
          "lock.yaml: repositories.a/c@x: sha and path are refused together",
          "lock.yaml: repositories.a/c@x.path: must be an absolute path",
          "lock.yaml: repositories.a/d@x.sha: must be a full commit SHA (40 lowercase hexadecimal digits)",
          "lock.yaml: repositories.a/e@x.path: must be an absolute path",
        ],
      ],
    ]
    for (const [text, lines] of cases) {
      writeFileSync(lockFile(home), text)
      const stderr = lines.map((l) => `theway: ${l}\n`).join("")
      for (const args of [["lock"], ["lock", "acme/tools@v1"], ["unlock", "acme/tools@v1"]]) {
        expect(run(fx, home, args)).toEqual({ status: 1, stdout: "", stderr })
      }
      expect(readLock(home)).toBe(text)
    }
    rmSync(lockFile(home))
    mkdirSync(lockFile(home))
    const res = run(fx, home, ["lock"])
    expect([res.status, res.stdout]).toEqual([1, ""])
    expect(res.stderr).toMatch(/^theway: lock\.yaml: cannot be read: .+\n$/)
    expect(cacheNames(home)).toEqual([".lock"])
  },
  SLOW,
)

test(
  "a global post-checkout hook does not run during lock",
  () => {
    const { home, fx } = setup()
    acmeTools(fx)
    const hooks = join(fx.base, "hooks")
    const marker = join(fx.base, "hook-ran")
    put(join(hooks, "post-checkout"), `#!/bin/sh\necho ran > "${marker.replace(/\\/g, "/")}"\n`)
    spawnSync("chmod", ["+x", join(hooks, "post-checkout")])
    const config = { "core.hooksPath": hooks }
    // The hook runs for a plain checkout in this environment, so its absence below is theway's doing.
    const clone = join(fx.base, "clone")
    const control = spawnSync("git", ["clone", "-q", "https://github.com/acme/tools", clone], {
      encoding: "utf-8",
      env: fx.env(home, config),
    })
    expect(control.status).toBe(0)
    expect(existsSync(marker)).toBe(true)
    rmSync(marker)
    expect(run(fx, home, ["lock", "acme/tools@v1"], config).status).toBe(0)
    expect(existsSync(marker)).toBe(false)
  },
  SLOW,
)

test(
  "a symlink of the commit is a regular file in the cache",
  () => {
    const { home, fx } = setup()
    const r = fx.repo("acme", "tools")
    const sha = r.commit("links", { "a.md": "a\n" }, { "link.md": "../../../outside", "inner.md": "a.md" })
    expect(run(fx, home, ["lock", "acme/tools@main"]).status).toBe(0)
    const dir = cacheOf(home, "acme", "tools", sha)
    for (const name of ["link.md", "inner.md"]) expect(lstatSync(join(dir, name)).isFile()).toBe(true)
    expect(tree(dir)).toEqual({ "a.md": "a\n", "inner.md": "a.md", "link.md": "../../../outside" })
  },
  SLOW,
)

// ---- A local folder in place of a commit ----

/** A fresh folder of prompts standing in for a repository not published anywhere, at its physical path. */
function sourceFolder(): string {
  const dir = physical(mkdtempSync(join(tmpdir(), "theway-src-")))
  cleanups.push(() => rmSync(dir, { recursive: true, force: true }))
  put(join(dir, "prompts", "tag.md"), "tag\n")
  return dir
}

/** The entries of the lock file as read back, by key. */
const entriesOf = (home: string): Record<string, Record<string, string>> =>
  (parse(readLock(home)) as { repositories: Record<string, Record<string, string>> }).repositories

/** The fixture environment with no git on the PATH: any `git` process theway starts fails. */
function noGitEnv(fx: Fixtures, home: string): Record<string, string> {
  const emptyPath = mkdtempSync(join(tmpdir(), "theway-nopath-"))
  cleanups.push(() => rmSync(emptyPath, { recursive: true, force: true }))
  const env = fx.env(home)
  for (const k of Object.keys(env)) if (k.toUpperCase() === "PATH") delete env[k]
  env.PATH = emptyPath
  return env
}

test(
  "lock --path writes the folder made absolute for a repository that exists nowhere, with no git, and prints its line",
  () => {
    const { home, fx } = setup()
    const src = sourceFolder()
    const parent = join(src, "..")
    const rel = src.slice(parent.length + 1)
    const res = spawnSync(THEWAY_BIN, ["lock", "acme/tools@v1", "--path", join(rel, "prompts", "..")], {
      cwd: parent,
      encoding: "utf-8",
      env: noGitEnv(fx, home),
    })
    expect([res.status, res.stdout, res.stderr]).toEqual([0, `acme/tools@v1: uses ${src}\n`, ""])
    expect(entriesOf(home)).toEqual({ "acme/tools@v1": { path: src } })
    expect(cacheNames(home)).toEqual([".lock"])
    // The folder is read in place: its files stay where they are.
    expect(tree(src)).toEqual({ "prompts/tag.md": "tag\n" })
  },
  SLOW,
)

test(
  "each case of lock on a folder entry: lock, the list, --update with no ref, --update of its ref, unlock",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const src = sourceFolder()
    run(fx, home, ["lock", "acme/tools@main"])
    expect(run(fx, home, ["lock", "acme/tools@v1", "--path", src])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: uses ${src}\n`,
      stderr: "",
    })
    const text = readLock(home)
    expect(run(fx, home, ["lock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: uses ${src}\n`,
      stderr: "",
    })
    expect(readLock(home)).toBe(text)
    expect(run(fx, home, ["lock"])).toEqual({
      status: 0,
      stdout: `acme/tools@main  ${first}  cached\nacme/tools@v1  ${src}  folder\n`,
      stderr: "",
    })
    expect(run(fx, home, ["lock", "--update"])).toEqual({
      status: 0,
      stdout: `acme/tools@main: already at ${first}\nacme/tools@v1: uses ${src}\n`,
      stderr: "",
    })
    expect(readLock(home)).toBe(text)
    rmSync(src, { recursive: true })
    expect(run(fx, home, ["lock"]).stdout).toBe(`acme/tools@main  ${first}  cached\nacme/tools@v1  ${src}  missing\n`)
    mkdirSync(src)
    expect(run(fx, home, ["lock", "--update", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: ${src} -> ${first}\n`,
      stderr: "",
    })
    expect(readLock(home)).toBe(lockText({ "acme/tools@main": first, "acme/tools@v1": first }))
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    expect(tmpLeft(home)).toEqual([])

    put(join(src, "prompts", "tag.md"), "tag\n")
    run(fx, home, ["lock", "acme/tools@v1", "--path", src])
    expect(run(fx, home, ["unlock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: "acme/tools@v1: unlocked\n",
      stderr: "",
    })
    expect(readLock(home)).toBe(lockText({ "acme/tools@main": first }))
    expect(tree(src)).toEqual({ "prompts/tag.md": "tag\n" })
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
  },
  SLOW,
)

test(
  "lock --path in place of a commit removes the commit's folder unless another entry names it",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const src = sourceFolder()
    run(fx, home, ["lock", "acme/tools@v1"])
    writeFileSync(lockFile(home), lockText({ "acme/tools@v1": first, "ACME/Tools@pin": first }))
    // Both keys share the one cache folder, named in lower case.
    expect(run(fx, home, ["lock", "acme/tools@v1", "--path", src]).status).toBe(0)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    expect(entriesOf(home)).toEqual({ "ACME/Tools@pin": { sha: first }, "acme/tools@v1": { path: src } })
    expect(run(fx, home, ["lock", "ACME/Tools@pin", "--path", src]).status).toBe(0)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(false)
    expect(cacheNames(home)).toEqual([".lock"])
    expect(entriesOf(home)).toEqual({ "ACME/Tools@pin": { path: src }, "acme/tools@v1": { path: src } })
  },
  SLOW,
)

test(
  "each error line of lock --path, with exit 1, and nothing written",
  () => {
    const { home, fx } = setup()
    const src = sourceFolder()
    const file = join(src, "prompts", "tag.md")
    const absent = join(src, "absent")
    const cases: [string[], string][] = [
      [["lock", "--path", src], "--path takes exactly one <owner>/<repo>@<ref>"],
      [["lock", "acme/a@v1", "acme/b@v1", "--path", src], "--path takes exactly one <owner>/<repo>@<ref>"],
      [["lock", "--update", "acme/a@v1", "--path", src], "--path and --update are refused together"],
      [["lock", "acme", "--path", src], "invalid repository 'acme': must be <owner>/<repo>@<ref>"],
      [["lock", "acme/a@v1", "--path", file], `${file} is not a folder`],
      [["lock", "acme/a@v1", "--path", absent], `${absent} is not a folder`],
    ]
    for (const [args, line] of cases) {
      expect(run(fx, home, args)).toEqual({ status: 1, stdout: "", stderr: `theway: ${line}\n` })
    }
    expect(existsSync(lockFile(home))).toBe(false)
  },
  SLOW,
)

// ---- Two theway at once, and what an interrupted one left ----

/** The tests that put a shell script first on the PATH as `git` run on Unix only. */
const ON_WINDOWS = process.platform === "win32"

/** The fixture environment of `home` with a `git` first on the PATH that sleeps 1 s before each process. */
function slowEnv(fx: Fixtures, home: string): Record<string, string> {
  const dir = slowGitDir()
  cleanups.push(() => rmSync(dir, { recursive: true, force: true }))
  const env = fx.env(home)
  env.PATH = `${dir}:${env.PATH ?? ""}`
  return env
}

/** Runs the binary in the background in `env`. */
const start = (home: string, args: string[], env: Record<string, string>): Promise<Ran> =>
  runAsync(THEWAY_BIN, args, { cwd: home, env })

/** The line a theway prints while another holds the lock of `home`. */
const waitingLine = (home: string): string =>
  `theway: warning: waiting for the file lock on ${join(home, "cache", ".lock")}\n`

test.skipIf(ON_WINDOWS)(
  "two theway lock at once keep both entries",
  async () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const slow = fx.repo("acme", "slow")
    const slowSha = slow.commit("one", { "a.md": "a\n" })
    slow.git("tag", "v1")
    const a = start(home, ["lock", "acme/slow@v1"], slowEnv(fx, home))
    await until(() => tmpLeft(home).length > 0)
    const b = await start(home, ["lock", "acme/tools@v1"], fx.env(home))
    const doneA = await a
    expect([doneA.status, b.status]).toEqual([0, 0])
    expect(readLock(home)).toBe(lockText({ "acme/slow@v1": slowSha, "acme/tools@v1": first }))
    expect(b).toEqual({ status: 0, stdout: `acme/tools@v1: locked to ${first}\n`, stderr: waitingLine(home) })
  },
  SLOW,
)

test.skipIf(ON_WINDOWS)(
  "two theway lock of one new ref both succeed",
  async () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    const [a, b] = await Promise.all([
      start(home, ["lock", "acme/tools@v1"], slowEnv(fx, home)),
      start(home, ["lock", "acme/tools@v1"], slowEnv(fx, home)),
    ])
    expect([a.status, b.status]).toEqual([0, 0])
    expect([a.stdout, b.stdout].sort()).toEqual([
      `acme/tools@v1: already locked to ${first}\n`,
      `acme/tools@v1: locked to ${first}\n`,
    ])
    expect([a.stderr, b.stderr].sort()).toEqual(["", waitingLine(home)])
    expect(readLock(home)).toBe(lockText({ "acme/tools@v1": first }))
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test.skipIf(ON_WINDOWS || process.getuid?.() === 0)(
  "a commit folder a removal left in part is fetched again",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    expect(run(fx, home, ["lock", "acme/tools@v1"]).status).toBe(0)
    // A read-only folder in the commit's folder makes the removal stop part-way.
    const ro = join(cacheOf(home, "acme", "tools", first), "ro")
    put(join(ro, "f"), "f\n")
    chmodSync(ro, 0o555)
    try {
      expect(run(fx, home, ["unlock", "acme/tools@v1"]).status).toBe(1)
      expect(run(fx, home, ["lock", "acme/tools@v1"])).toEqual({
        status: 0,
        stdout: `acme/tools@v1: locked to ${first}\n`,
        stderr: "",
      })
      expect(tree(cacheOf(home, "acme", "tools", first))).toEqual({
        "prompts/review.md": "review v1\n",
        "workflows/old.yaml": "old\n",
      })
    } finally {
      spawnSync("chmod", ["-R", "u+w", home])
    }
  },
  SLOW,
)

test(
  "a fetch removes the scratch folders an interrupted one left",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    put(join(home, "cache", ".tmp-999-deadbeef", "x"), "x\n")
    expect(run(fx, home, ["lock", "acme/tools@v1"])).toEqual({
      status: 0,
      stdout: `acme/tools@v1: locked to ${first}\n`,
      stderr: "",
    })
    expect(tmpLeft(home)).toEqual([])
  },
  SLOW,
)

test(
  "a cache folder is named in lower case",
  () => {
    const { home, fx } = setup()
    const r = fx.repo("ACME", "Tools")
    const sha = r.commit("one", { "a.md": "a\n" })
    r.git("tag", "v1")
    expect(run(fx, home, ["lock", "ACME/Tools@v1"])).toEqual({
      status: 0,
      stdout: `ACME/Tools@v1: locked to ${sha}\n`,
      stderr: "",
    })
    expect(readdirSync(join(home, "cache")).filter((n) => !n.startsWith("."))).toEqual(["acme"])
    expect(readdirSync(join(home, "cache", "acme"))).toEqual(["tools"])
    expect(readdirSync(join(home, "cache", "acme", "tools"))).toEqual([sha])
    expect(readLock(home)).toBe(lockText({ "ACME/Tools@v1": sha }))
  },
  SLOW,
)

test(
  "the lock file is created empty by the commands that take it, and never by the listing",
  () => {
    const { home, fx } = setup()
    acmeTools(fx)
    expect(run(fx, home, ["lock"]).status).toBe(0)
    expect(existsSync(join(home, "cache"))).toBe(false)
    expect(run(fx, home, ["lock", "acme/tools@v1"]).status).toBe(0)
    expect(readFileSync(join(home, "cache", ".lock"), "utf-8")).toBe("")
    expect(cacheNames(home)).toEqual([".lock", "acme"])
  },
  SLOW,
)

test(
  "the same repository locked under two letter cases has one commit folder, kept until its last entry goes",
  () => {
    const { home, fx } = setup()
    const { first } = acmeTools(fx)
    run(fx, home, ["lock", "acme/tools@v1"])
    writeFileSync(lockFile(home), lockText({ "acme/tools@v1": first, "ACME/Tools@pin": first }))
    // The folder of acme/tools holds the commit of ACME/Tools: nothing is fetched.
    expect(run(fx, home, ["lock", "ACME/Tools@pin"])).toEqual({
      status: 0,
      stdout: `ACME/Tools@pin: already locked to ${first}\n`,
      stderr: "",
    })
    expect(run(fx, home, ["lock"]).stdout).toBe(`ACME/Tools@pin  ${first}  cached\nacme/tools@v1  ${first}  cached\n`)
    expect(cacheNames(home)).toEqual([".lock", "acme"])
    expect(readdirSync(join(home, "cache", "acme", "tools"))).toEqual([first])
    expect(run(fx, home, ["unlock", "acme/tools@v1"]).status).toBe(0)
    expect(existsSync(cacheOf(home, "acme", "tools", first))).toBe(true)
    expect(run(fx, home, ["unlock", "ACME/Tools@pin"]).status).toBe(0)
    expect(cacheNames(home)).toEqual([".lock"])
  },
  SLOW,
)
