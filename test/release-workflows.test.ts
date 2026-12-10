import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { parse } from "yaml"

const WORKFLOWS = join(import.meta.dirname, "..", ".github", "workflows")

type Step = { name?: string; if?: string; run?: string }
type Job = {
  needs?: string | string[]
  if?: string
  "runs-on"?: string
  uses?: string
  with?: Record<string, unknown>
  permissions?: unknown
  outputs?: Record<string, string>
  strategy?: { matrix?: { include?: Record<string, string>[] } }
  steps?: Step[]
}
type Workflow = { on?: Record<string, unknown>; permissions?: unknown; jobs: Record<string, Job> }

const load = (file: string) => parse(readFileSync(join(WORKFLOWS, file), "utf-8")) as Workflow
const theway = load("theway.yml")
const release = load("release-please.yml")
const build = load("build.yml")

/** The steps of the `test` job that run only on Linux: the platform does not change their result. */
const LINUX_ONLY_STEPS = [
  "Lint install script",
  "Parse install.ps1",
  "Check coverage of theway-agents.js",
  "Install Claude Code CLI",
  "Validate plugin",
]

/** The run lines of a job's steps that mention the Claude Code package. */
const claudeCodeLines = (job: Job) =>
  (job.steps ?? [])
    .flatMap((s) => (s.run ?? "").split("\n").map((l) => l.trim()))
    .filter((l) => l.includes("@anthropic-ai/claude-code"))

test("release-please.yml's checks job runs exactly theway.yml's test steps", () => {
  expect(release.jobs.checks.steps).toEqual(theway.jobs.test.steps)
})

const RELEASED = "needs.release-please.outputs.release_created == 'true'"

test("release-please exposes the release's tag, version and commit", () => {
  expect(release.jobs["release-please"].outputs).toEqual({
    release_created: "${{ steps.release.outputs.release_created }}",
    tag_name: "${{ steps.release.outputs.tag_name }}",
    version: "${{ steps.release.outputs.version }}",
    sha: "${{ steps.release.outputs.sha }}",
  })
})

test("every job after release-please runs only on a release, with its own permissions", () => {
  expect(release.permissions).toBeUndefined()
  expect(release.jobs["release-please"].permissions).toEqual({})
  const jobs = Object.entries(release.jobs).filter(([name]) => name !== "release-please")
  expect(jobs.map(([name]) => name)).toEqual(["checks", "build", "assets", "homebrew", "publish"])
  expect(jobs.filter(([, job]) => job.if !== RELEASED).map(([name]) => name)).toEqual([])
  expect(Object.fromEntries(jobs.map(([name, job]) => [name, job.permissions]))).toEqual({
    checks: { contents: "read" },
    build: { contents: "read" },
    assets: { contents: "write" },
    homebrew: { contents: "read" },
    publish: { contents: "read", "id-token": "write" },
  })
})

test("a release builds the binaries at the release commit, uploads the assets, then publishes", () => {
  expect(release.jobs.checks.needs).toBe("release-please")
  expect(release.jobs.build.needs).toBe("release-please")
  expect(release.jobs.build.uses).toBe("./.github/workflows/build.yml")
  expect(release.jobs.build.with).toEqual({ ref: "${{ needs.release-please.outputs.sha }}" })
  expect(release.jobs.assets.needs).toEqual(["release-please", "checks", "build"])
  expect(release.jobs.homebrew.needs).toEqual(["release-please", "assets"])
  expect(release.jobs.publish.needs).toEqual(["release-please", "assets"])
})

test("publish runs no bun: it packs the built binaries and notices", () => {
  const runs = (release.jobs.publish.steps ?? []).map((s) => s.run ?? "").join("\n")
  expect(runs).not.toContain("bun")
  expect(runs).toContain("npm publish")
})

test("theway.yml grants its token read-only contents", () => {
  expect(theway.permissions).toEqual({ contents: "read" })
})

test("both workflows install a pinned Claude Code", () => {
  const unpinned = [theway, release].flatMap((w) =>
    Object.values(w.jobs).flatMap((j) => claudeCodeLines(j).filter((l) => !/@anthropic-ai\/claude-code@\S+/.test(l))),
  )
  expect(unpinned).toEqual([])
})

test("build.yml builds the eight release targets on their native runners", () => {
  expect(build.jobs.build.strategy?.matrix?.include).toEqual([
    { target: "aarch64-apple-darwin", runner: "macos-15", archive: "theway-aarch64-apple-darwin.tar.gz" },
    { target: "x86_64-apple-darwin", runner: "macos-15", archive: "theway-x86_64-apple-darwin.tar.gz" },
    {
      target: "x86_64-unknown-linux-gnu",
      runner: "ubuntu-24.04",
      archive: "theway-x86_64-unknown-linux-gnu.tar.gz",
    },
    {
      target: "aarch64-unknown-linux-gnu",
      runner: "ubuntu-24.04-arm",
      archive: "theway-aarch64-unknown-linux-gnu.tar.gz",
    },
    {
      target: "x86_64-unknown-linux-musl",
      runner: "ubuntu-24.04",
      archive: "theway-x86_64-unknown-linux-musl.tar.gz",
    },
    {
      target: "aarch64-unknown-linux-musl",
      runner: "ubuntu-24.04-arm",
      archive: "theway-aarch64-unknown-linux-musl.tar.gz",
    },
    { target: "x86_64-pc-windows-msvc", runner: "windows-2025", archive: "theway-x86_64-pc-windows-msvc.zip" },
    { target: "aarch64-pc-windows-msvc", runner: "windows-11-arm", archive: "theway-aarch64-pc-windows-msvc.zip" },
  ])
  expect(build.jobs.build.needs).toBe("client")
})

test("the glibc targets build in a manylinux2014 image named by digest, and the npm package takes all eight", () => {
  const glibc = (build.jobs.build.steps ?? []).find(
    (s) => s.name === "Build" && s.if === "endsWith(matrix.target, '-linux-gnu')",
  )
  for (const arch of ["x86_64", "aarch64"]) {
    expect(glibc?.run).toMatch(new RegExp(`quay\\.io/pypa/manylinux2014_${arch}@sha256:[0-9a-f]{64}`))
  }
  const extract = (release.jobs.publish.steps ?? []).find((s) => s.name === "Extract binaries")?.run ?? ""
  const targets = (build.jobs.build.strategy?.matrix?.include ?? []).map((e) => e.target)
  expect(targets).toHaveLength(8)
  expect(targets.filter((t) => !extract.includes(t))).toEqual([])
})

test("build.yml runs on pull requests that touch the binary's inputs, and is callable with a ref", () => {
  expect(build.on?.pull_request).toEqual({
    paths: ["cli/**", "plugin/**", "src/**", "scripts/**", "package.json", "bun.lock", ".github/workflows/build.yml"],
  })
  const call = build.on?.workflow_call as { inputs?: Record<string, unknown> }
  expect(Object.keys(call.inputs ?? {})).toEqual(["ref"])
  expect(build.permissions).toEqual({ contents: "read" })
})

test("theway.yml's test-macos runs the test job's steps on macOS, without the Linux-only steps", () => {
  const macos = theway.jobs["test-macos"]
  expect(macos["runs-on"]).toBe("macos-15")
  const linuxOnly = (theway.jobs.test.steps ?? []).filter((s) => LINUX_ONLY_STEPS.includes(s.name ?? ""))
  expect(linuxOnly.map((s) => s.name)).toEqual(LINUX_ONLY_STEPS)
  expect(macos.steps).toEqual((theway.jobs.test.steps ?? []).filter((s) => !LINUX_ONLY_STEPS.includes(s.name ?? "")))
})
