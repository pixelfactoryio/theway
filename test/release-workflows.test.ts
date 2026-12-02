import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { parse } from "yaml"

const WORKFLOWS = join(import.meta.dirname, "..", ".github", "workflows")

type Step = { name?: string; run?: string }
type Job = {
  needs?: string | string[]
  if?: string
  "runs-on"?: string
  strategy?: { matrix?: { include?: Record<string, string>[] } }
  steps?: Step[]
}
type Workflow = { on?: Record<string, unknown>; permissions?: unknown; jobs: Record<string, Job> }

const load = (file: string) => parse(readFileSync(join(WORKFLOWS, file), "utf-8")) as Workflow
const theway = load("theway.yml")
const release = load("release-please.yml")
const build = load("build.yml")

/** The steps of the `test` job that run only on Linux: the platform does not change their result. */
const LINUX_ONLY_STEPS = ["Install Claude Code CLI", "Validate plugin"]

/** The run lines of a job's steps that mention the Claude Code package. */
const claudeCodeLines = (job: Job) =>
  (job.steps ?? [])
    .flatMap((s) => (s.run ?? "").split("\n").map((l) => l.trim()))
    .filter((l) => l.includes("@anthropic-ai/claude-code"))

test("release-please.yml's checks job runs exactly theway.yml's test steps", () => {
  expect(release.jobs.checks.steps).toEqual(theway.jobs.test.steps)
})

test("checks runs only on a release and publish needs it", () => {
  expect(release.jobs.checks.needs).toBe("release-please")
  expect(release.jobs.checks.if).toBe(release.jobs.publish.if)
  expect(release.jobs.publish.needs).toEqual(["release-please", "checks"])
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

test("build.yml builds the six release targets on their native runners", () => {
  expect(build.jobs.build.strategy?.matrix?.include).toEqual([
    { target: "aarch64-apple-darwin", runner: "macos-15", archive: "theway-aarch64-apple-darwin.tar.gz" },
    { target: "x86_64-apple-darwin", runner: "macos-15", archive: "theway-x86_64-apple-darwin.tar.gz" },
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
