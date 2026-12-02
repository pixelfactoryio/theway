import { afterEach, expect, test } from "bun:test"
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join, relative, resolve, sep } from "node:path"
import { parse } from "yaml"
import { dashboardOf, put, stopDashboards } from "./helpers"

const KEY = "-p"
const temps: string[] = []

afterEach(async () => {
  await stopDashboards()
  for (const d of temps.splice(0)) rmSync(d, { recursive: true, force: true })
})

const REVIEW =
  "---\ndescription: Review it\nmodel: opus\ninputs:\n  change:\n    description: The change\n---\nReview.\n"
const FIX = "---\ndescription: Fix it\nmodel: sonnet\n---\nFix.\n"
const AGENTS =
  "# The agents workflow\nversion: theway.workflow/v1beta1\ndescription: Agents\nruns-on: agents\ninputs:\n  change:\n    description: The change\nsteps:\n  - uses: prompts/review.md   # review first\n    with:\n      change: ${{ inputs.change }}\n\n  - uses: prompts/fix.md\n"

/** A temporary home with one project (`-p`), the global prompts `review` and `fix`, and the global workflow `agents`. */
function home(): string {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "theway-routes-")))
  temps.push(dir)
  mkdirSync(join(dir, "projects", KEY, "changes"), { recursive: true })
  put(join(dir, "prompts", "review.md"), REVIEW)
  put(join(dir, "prompts", "fix.md"), FIX)
  put(join(dir, "workflows", "agents.yaml"), AGENTS)
  return dir
}

type Res = { status: number; body: Record<string, unknown> }

async function post(h: string, path: string, body: unknown): Promise<Res> {
  const res = await (
    await dashboardOf(h)
  ).request(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  })
  return { status: res.status, body: (await res.json()) as Record<string, unknown> }
}

const edit = (h: string, text: string, e: unknown, project: string | null = null) =>
  post(h, "/api/workflows/edit", { project, name: "agents", text, edit: e })

test("an edit gives the edited text with its lines and view, keeps comments and blank lines, and writes nothing", async () => {
  const h = home()
  const res = await edit(h, AGENTS, { kind: "move-step", index: 1, delta: -1 })
  expect(res.status).toBe(200)
  const text = res.body.text as string
  expect(text).toContain("# The agents workflow")
  expect(text).toContain("# review first")
  expect((parse(text) as { steps: { uses: string }[] }).steps.map((s) => s.uses)).toEqual([
    "prompts/fix.md",
    "prompts/review.md",
  ])
  expect(res.body.errors).toEqual([])
  const view = res.body.view as { drawing: { steps: { name: string; description: string | null }[] } }
  expect(view.drawing.steps.map((s) => [s.name, s.description])).toEqual([
    ["fix", "Fix it"],
    ["review", "Review it"],
  ])
  expect(readFileSync(join(h, "workflows", "agents.yaml"), "utf-8")).toBe(AGENTS)
  expect(readdirSync(join(h, "workflows"))).toEqual(["agents.yaml"])
})

test("an edit naming a prompt takes the prompts list's row: its required inputs, and an unlisted prompt changes nothing", async () => {
  const h = home()
  const added = await edit(h, AGENTS, { kind: "add-step", at: 2, prompt: { name: "fix", project: null } })
  expect((parse(added.body.text as string) as { steps: unknown[] }).steps).toHaveLength(3)
  const unknown = await edit(h, AGENTS, { kind: "add-step", at: 0, prompt: { name: "fix", project: KEY } })
  expect(unknown.status).toBe(200)
  expect(unknown.body.text).toBe(AGENTS)
})

test("an edit that cannot apply gives the text back, with its view", async () => {
  const h = home()
  const res = await edit(h, AGENTS, { kind: "remove-step", index: 9 })
  expect(res.status).toBe(200)
  expect(res.body.text).toBe(AGENTS)
  expect((res.body.view as { drawing: unknown }).drawing).not.toBeNull()
})

test("an edit's body is checked: an unknown kind, a field of the wrong type, or no edit is 400; an unknown project 404", async () => {
  const h = home()
  expect((await edit(h, AGENTS, { kind: "drop-table" })).status).toBe(400)
  expect((await edit(h, AGENTS, { kind: "move-step", index: 0, delta: 2 })).status).toBe(400)
  expect((await edit(h, AGENTS, { kind: "tries", index: 0, tries: "3" })).status).toBe(400)
  expect((await post(h, "/api/workflows/edit", { project: null, name: "agents", text: AGENTS })).status).toBe(400)
  expect((await edit(h, AGENTS, { kind: "add-input" }, "-nope")).status).toBe(404)
})

test("the check and the file route give a workflow's view; a file that cannot be drawn gives its reason", async () => {
  const h = home()
  const checked = await post(h, "/api/check", { kind: "workflows", project: null, name: "agents", text: "a: [" })
  const view = checked.body.view as { drawing: unknown; reason: string; form: unknown; steps: unknown[] }
  expect(view.drawing).toBeNull()
  expect(view.reason).toStartWith("invalid YAML")
  expect(view.steps).toEqual([])
})

test("new-file-text gives an Empty file's text, its description written as YAML", async () => {
  const h = home()
  const res = await post(h, "/api/new-file-text", { kind: "workflows", description: "Run: it" })
  expect(res.status).toBe(200)
  expect(parse(res.body.text as string)).toMatchObject({ description: "Run: it", steps: [] })
  expect((await post(h, "/api/new-file-text", { kind: "changes", description: "x" })).status).toBe(400)
})

test("changes/check gives a change.yaml text's lines", async () => {
  const h = home()
  const ok = await post(h, "/api/changes/check", {
    text: "version: theway.change/v1beta1\ndescription: Do it\ntasks:\n  - text: a\n",
  })
  expect(ok.body).toEqual({ errors: [] })
  const bad = await post(h, "/api/changes/check", { text: "version: theway.change/v1beta1\ntasks: []\n" })
  expect((bad.body.errors as unknown[]).length).toBeGreaterThan(0)
  expect((await post(h, "/api/changes/check", { text: 3 })).status).toBe(400)
})

/** The modules outside `src/dashboard/client` that the client may import, relative to `src/` and without extension. */
const CLIENT_SHARED = [
  "dashboard/contract",
  "dashboard/find-prompt",
  "core/change-names",
  "core/language-schema",
  "core/text",
]

test("the dashboard's client imports from outside its folder only the shared modules, and never the yaml package", () => {
  const src = join(import.meta.dirname, "..", "src")
  const client = join(src, "dashboard", "client")
  const files = (readdirSync(client, { recursive: true }) as string[]).filter((f) => /\.tsx?$/.test(f))
  const offending = files.flatMap((f) => {
    const text = readFileSync(join(client, f), "utf-8")
    const specifiers = [...text.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)["']([^"']+)["']/g)].map((m) => m[1] as string)
    return specifiers
      .filter((spec) => {
        if (spec === "yaml" || spec.startsWith("yaml/")) return true
        if (!spec.startsWith(".")) return false
        const target = resolve(dirname(join(client, f)), spec)
        if (!relative(client, target).startsWith("..")) return false
        return !CLIENT_SHARED.includes(
          relative(src, target)
            .split(sep)
            .join("/")
            .replace(/\.tsx?$/, ""),
        )
      })
      .map((spec) => `${f}: ${spec}`)
  })
  expect(offending).toEqual([])
})
