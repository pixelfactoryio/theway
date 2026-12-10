import { expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { drive, THEWAY_BIN } from "./helpers"

// The fixtures of `theway run`'s control flow and prompts: theway-agents.js must give, for each case, the status, the
// error, the reports and every call's model and prompt the case expects. The cargo tests of `run` check the same.

const FIXTURES = join(import.meta.dirname, "fixtures", "run")

type Answer = { result: string; report: string } | null | { throw: string }
type Fixture = {
  workflow: { steps: unknown[] }
  script: Record<string, Answer[]>
  expected: {
    status: string
    error: string | null
    reports: { label: string; round: number; result: string; report: string }[]
    calls: { label: string; model: string | null; prompt: string }[]
  }
}

const authority = (() => {
  const res = spawnSync(THEWAY_BIN, ["authority"], { encoding: "utf-8" })
  if (res.status !== 0) throw new Error(`theway authority: ${res.stderr}`)
  return res.stdout
})()

const cases = readdirSync(FIXTURES).filter((f) => f.endsWith(".json"))

test("the fixtures hold every case of the control flow", () => {
  expect(cases.length).toBe(16)
})

for (const file of cases) {
  test(`theway-agents.js gives the outcome and the prompts of the fixture ${file}`, async () => {
    const fixture = JSON.parse(readFileSync(join(FIXTURES, file), "utf-8")) as Fixture
    const script: Record<string, unknown[]> = {}
    for (const [label, answers] of Object.entries(fixture.script))
      script[label] = answers.map((a) => (a !== null && "throw" in a ? new Error(a.throw) : a))
    const { result, calls } = await drive(
      {
        repo: "/r",
        home: "/h",
        projectDir: "/h/projects/p",
        authority,
        workflow: fixture.workflow,
        steps: fixture.workflow.steps.map((_, i) => i),
        reports: [],
      },
      script,
    )
    expect(result).toEqual({
      status: fixture.expected.status,
      error: fixture.expected.error,
      reports: fixture.expected.reports,
    })
    expect(
      calls.map((c) => ({ label: c.label, model: (c.opts.model as string | undefined) ?? null, prompt: c.text })),
    ).toEqual(
      fixture.expected.calls.map((c) => ({
        ...c,
        prompt: c.prompt.replace("<authority>", () => authority.trimEnd()),
      })),
    )
  })
}
