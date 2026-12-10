import { expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { drive, THEWAY_BIN } from "./helpers"

// The cases are the contract of the control flow and the prompts of theway-agents.js: for each case, the script must
// give the status, the error, the reports and every call's step, model and prompt the case expects. They are checked here,
// and by programs that run workflows themselves.

const REPO = join(import.meta.dirname, "..")
const RUN = join(import.meta.dirname, "fixtures", "run")
const CASES = join(RUN, "cases")

type Answer = { result: string; report: string } | null | { throw: string }
type Case = {
  context: { repo: string; home: string; projectDir: string }
  workflow: { steps: unknown[] }
  script: Record<string, Answer[]>
  expected: {
    status: string
    error: string | null
    reports: { label: string; round: number; result: string; report: string }[]
    calls: { label: string; step: string; model: string | null; prompt: string }[]
  }
}

const authority = (() => {
  const res = spawnSync(THEWAY_BIN, ["authority"], { encoding: "utf-8" })
  if (res.status !== 0) throw new Error(`theway authority: ${res.stderr}`)
  return res.stdout
})()

/** The case files, in ascending order of file name (code unit order). */
const cases = readdirSync(CASES)
  .filter((f) => f.endsWith(".json"))
  .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))

/** The rules version and the digest of the cases, as `rules.json` holds them. */
const rules = JSON.parse(readFileSync(join(RUN, "rules.json"), "utf-8")) as { version: number; digest: string }

test("the cases hold every case of the control flow", () => {
  expect(cases.length).toBeGreaterThanOrEqual(16)
})

test("rules.json holds the digest of the cases", () => {
  const hash = createHash("sha256")
  for (const file of cases) {
    hash.update(`${file}\n`)
    hash.update(readFileSync(join(CASES, file)))
  }
  const digest = hash.digest("hex")
  if (digest !== rules.digest)
    throw new Error(
      `the digest of test/fixtures/run/cases is ${digest}, not the one of rules.json: when a case was added, removed or changed, raise version by one in rules.json and in the binary, then set digest`,
    )
})

test("theway workflow prints the rules version of rules.json", () => {
  const home = mkdtempSync(join(tmpdir(), "theway-rules-"))
  try {
    for (const folder of ["workflows", "prompts"])
      cpSync(join(REPO, "test", "fixtures", "home", folder), join(home, folder), { recursive: true })
    const res = spawnSync(THEWAY_BIN, ["workflow", "agents", "--input", "change=add-foo", "--compact"], {
      cwd: REPO,
      encoding: "utf-8",
      env: { ...process.env, THEWAY_HOME: home },
    })
    expect([res.status, res.stderr]).toEqual([0, ""])
    expect((JSON.parse(res.stdout) as { rules: unknown }).rules).toBe(rules.version)
  } finally {
    rmSync(home, { recursive: true, force: true })
  }
})

for (const file of cases) {
  test(`theway-agents.js gives the outcome and the prompts of the case ${file}`, async () => {
    const c = JSON.parse(readFileSync(join(CASES, file), "utf-8")) as Case
    const script: Record<string, unknown[]> = {}
    for (const [label, answers] of Object.entries(c.script))
      script[label] = answers.map((a) => (a !== null && "throw" in a ? new Error(a.throw) : a))
    const { result, calls } = await drive(
      {
        ...c.context,
        authority,
        workflow: c.workflow,
        steps: c.workflow.steps.map((_, i) => i),
        reports: [],
      },
      script,
    )
    expect(result).toEqual({
      status: c.expected.status,
      error: c.expected.error,
      reports: c.expected.reports,
    })
    expect(
      calls.map((k) => ({
        label: k.label,
        step: k.opts.phase,
        model: (k.opts.model as string | undefined) ?? null,
        prompt: k.text,
      })),
    ).toEqual(
      c.expected.calls.map((call) => ({
        ...call,
        prompt: call.prompt.replace("<authority>", () => authority.trimEnd()),
      })),
    )
  })
}
