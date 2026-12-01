import { afterEach, expect, test } from "bun:test"
import { createHash } from "node:crypto"
import { mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, sep } from "node:path"
import { tildePath } from "../src/dashboard/changes"
import { dashboardOf, stopDashboards } from "./helpers"

const KEY = "-p"
const temps: string[] = []

afterEach(async () => {
  await stopDashboards()
  for (const d of temps.splice(0)) rmSync(d, { recursive: true, force: true })
})

function home(): string {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "theway-changes-")))
  temps.push(dir)
  mkdirSync(join(dir, "projects", KEY, "changes", "archive"), { recursive: true })
  return dir
}

const changes = (h: string): string => join(h, "projects", KEY, "changes")

const yaml = (description: string, done: boolean[]): string =>
  `version: theway.change/v1beta1\ndescription: ${description}\ntasks:\n${done.map((d, i) => `  - text: Task ${i + 1}\n    done: ${d}\n`).join("")}`

/** A change folder under `changes/` (or `changes/archive/`) with its `change.yaml` and Markdown files. */
function change(h: string, name: string, changeYaml: string | null, files: Record<string, string> = {}): string {
  const dir = join(changes(h), name)
  mkdirSync(dir, { recursive: true })
  if (changeYaml !== null) writeFileSync(join(dir, "change.yaml"), changeYaml)
  for (const [f, text] of Object.entries(files)) writeFileSync(join(dir, f), text)
  return dir
}

const sha = (text: string): string => createHash("sha256").update(text).digest("hex")

async function get(h: string, path: string): Promise<{ status: number; body: Record<string, unknown> }> {
  const res = await (await dashboardOf(h)).request(path)
  return { status: res.status, body: (await res.json()) as Record<string, unknown> }
}

/** A modification time as the binary writes a change's `updated`: whole seconds, no fraction. */
const seconds = (d: Date): string => new Date(Math.floor(d.getTime() / 1000) * 1000).toISOString().replace(".000Z", "Z")

test("GET …/changes lists the active changes by ID with their status, and the archived ones newest first", async () => {
  const h = home()
  const valid = change(h, "add-b", yaml("Bee", [true, false, false]))
  change(h, "add-a", yaml("Ay", [false]))
  change(h, "add-c", yaml("Sea", [true, true]))
  change(h, "add-d", "version: nope\n")
  const bare = change(h, "add-e", null)
  change(h, "archive/2026-01-02-add-x-01", yaml("X", [true]))
  change(h, "archive/2026-03-04-add-y", null, { "tasks.md": "- [x] old\n" })
  change(h, "archive/not-dated", null)
  const when = new Date("2026-11-12T10:00:00.000Z")
  utimesSync(join(valid, "change.yaml"), when, when)

  const { status, body } = await get(h, `/api/projects/${KEY}/changes`)
  expect(status).toBe(200)
  const active = body.active as { id: string; updated: string }[]
  expect(active.map((a) => a.id)).toEqual(["add-a", "add-b", "add-c", "add-d", "add-e"])
  expect(active[1]).toEqual({
    id: "add-b",
    description: "Bee",
    status: "in-progress",
    done: 1,
    total: 3,
    issues: [],
    updated: seconds(when),
  })
  expect(active[0]).toMatchObject({ status: "not-started", done: 0, total: 1 })
  expect(active[2]).toMatchObject({ status: "ready", done: 2, total: 2 })
  expect(active[3]).toMatchObject({ description: null, status: "invalid", done: 0, total: 0 })
  expect((active[3] as unknown as { issues: string[] }).issues).toEqual([
    "version: must be theway.change/v1beta1",
    "description: is required",
    "tasks: is required",
  ])
  // No `change.yaml`: the folder's own modification time.
  expect(active[4]).toMatchObject({
    status: "invalid",
    issues: ["not found"],
    updated: seconds(statSync(bare).mtime),
  })
  const archived = body.archived as { updated: string }[]
  expect(archived).toMatchObject([
    { dir: "2026-03-04-add-y", id: "add-y", date: "2026-03-04" },
    { dir: "2026-01-02-add-x-01", id: "add-x-01", date: "2026-01-02" },
  ])
  // No `change.yaml`: the folder's own modification time.
  expect(archived[0]?.updated).toBe(seconds(statSync(join(changes(h), "archive", "2026-03-04-add-y")).mtime))
})

test("GET …/changes orders one day's archives by when their change.yaml was last written, newest first", async () => {
  const h = home()
  const at = (name: string, iso: string) => {
    const dir = change(h, `archive/2026-11-16-${name}`, yaml(name, [true]))
    const when = new Date(iso)
    utimesSync(join(dir, "change.yaml"), when, when)
  }
  at("add-a", "2026-11-16T09:00:00.000Z")
  at("add-z", "2026-11-16T08:00:00.000Z")
  at("add-m", "2026-11-16T10:00:00.000Z")
  at("add-x-01", "2026-11-16T11:00:00.000Z")
  change(h, "archive/2026-11-15-add-old", yaml("Old", [true]))

  const { body } = await get(h, `/api/projects/${KEY}/changes`)
  const archived = body.archived as { id: string; updated: string }[]
  expect(archived.map((a) => a.id)).toEqual(["add-x-01", "add-m", "add-a", "add-z", "add-old"])
  expect(archived[0]?.updated).toBe("2026-11-16T11:00:00Z")
})

test("GET …/changes/:id gives the change, its tasks, its Markdown files in order, its folder and its series", async () => {
  const h = home()
  const dir = change(h, "add-x-03", yaml("Third", [true, false]), {
    "notes.md": "N",
    "zeta.md": "Z",
    "Beta.md": "B",
    "alpha.md": "A",
    "spec.md": "S",
    "design.md": "D",
    ".hidden.md": "H",
    "readme.txt": "T",
  })
  mkdirSync(join(dir, "folder.md"))
  change(h, "add-x-05", yaml("Fifth", [true]))
  change(h, "archive/2026-01-01-add-x-01", yaml("First", [true]))
  const when = new Date("2026-11-12T10:00:00.000Z")
  utimesSync(join(dir, "change.yaml"), when, when)

  const { status, body } = await get(h, `/api/projects/${KEY}/changes/add-x-03`)
  expect(status).toBe(200)
  expect(body).toEqual({
    id: "add-x-03",
    archived: null,
    ref: null,
    description: "Third",
    status: "in-progress",
    done: 1,
    total: 2,
    issues: [],
    tasks: [
      { text: "Task 1", done: true },
      { text: "Task 2", done: false },
    ],
    updated: seconds(when),
    folder: dir,
    files: ["spec.md", "design.md", "notes.md", "alpha.md", "Beta.md", "zeta.md"].map((name) => ({
      name,
      text: name[0]?.toUpperCase(),
      version: sha(name[0]?.toUpperCase() as string),
    })),
    changeFile: { text: yaml("Third", [true, false]), version: sha(yaml("Third", [true, false])), errors: [] },
    series: {
      id: "add-x",
      members: [
        {
          ordinal: "01",
          id: "add-x-01",
          active: null,
          archived: "2026-01-01-add-x-01",
          status: "archived",
          done: null,
          total: null,
        },
        { ordinal: "02", id: "add-x-02", active: null, archived: null, status: null, done: null, total: null },
        { ordinal: "03", id: "add-x-03", active: "add-x-03", archived: null, status: "in-progress", done: 1, total: 2 },
        { ordinal: "04", id: "add-x-04", active: null, archived: null, status: null, done: null, total: null },
        { ordinal: "05", id: "add-x-05", active: "add-x-05", archived: null, status: "ready", done: 1, total: 1 },
      ],
    },
  })
})

test("a change with no change.yaml has a null changeFile", async () => {
  const h = home()
  change(h, "add-none", null, { "spec.md": "S" })
  const { body } = await get(h, `/api/projects/${KEY}/changes/add-none`)
  expect(body).toMatchObject({
    status: "invalid",
    issues: ["not found"],
    changeFile: null,
    files: [{ name: "spec.md", text: "S", version: sha("S") }],
  })
})

test("an Invalid change has no description, tasks or counts, and its issues unchanged", async () => {
  const h = home()
  change(h, "add-bad", "version: theway.change/v1beta1\ndescription: ok\ntasks: []\n", { "spec.md": "S" })
  const { body } = await get(h, `/api/projects/${KEY}/changes/add-bad`)
  expect(body).toMatchObject({
    description: null,
    status: "invalid",
    done: 0,
    total: 0,
    tasks: [],
    issues: ["tasks: must be a list with at least one task"],
    series: null,
  })
})

test("GET …/changes/archive/:dir gives an archived change; one with only a tasks.md has issues and a tasks-md file", async () => {
  const h = home()
  const valid = change(h, "archive/2026-02-03-add-z-02", yaml("Zed", [true, true]), { "spec.md": "S" })
  const old = change(h, "archive/2025-12-01-add-old", null, { "tasks.md": "- [x] done\n" })

  const a = await get(h, `/api/projects/${KEY}/changes/archive/2026-02-03-add-z-02`)
  expect(a.status).toBe(200)
  expect(a.body).toMatchObject({
    id: "add-z-02",
    archived: "2026-02-03",
    ref: "2026-02-03-add-z-02",
    description: "Zed",
    status: "archived",
    done: 2,
    total: 2,
    issues: [],
    updated: seconds(statSync(join(valid, "change.yaml")).mtime),
    folder: valid,
    files: [{ name: "spec.md", text: "S" }],
    series: {
      id: "add-z",
      members: [
        { ordinal: "01", id: "add-z-01", active: null, archived: null, status: null, done: null, total: null },
        {
          ordinal: "02",
          id: "add-z-02",
          active: null,
          archived: "2026-02-03-add-z-02",
          status: "archived",
          done: null,
          total: null,
        },
      ],
    },
  })

  const b = await get(h, `/api/projects/${KEY}/changes/archive/2025-12-01-add-old`)
  expect(b.body).toEqual({
    id: "add-old",
    archived: "2025-12-01",
    ref: "2025-12-01-add-old",
    description: null,
    status: "archived",
    done: 0,
    total: 0,
    issues: ["not found"],
    tasks: [],
    // No `change.yaml`: the folder's own modification time.
    updated: seconds(statSync(old).mtime),
    folder: old,
    files: [{ name: "tasks.md", text: "- [x] done\n" }],
    series: null,
  })
})

test("a series ordinal is filled by its active folder before archived ones, else by the newest archive folder", async () => {
  const h = home()
  change(h, "add-s-01", yaml("Active one", [false]))
  change(h, "archive/2026-05-01-add-s-01", yaml("Archived one", [true]))
  change(h, "archive/2026-01-01-add-s-02", yaml("Old two", [true]))
  change(h, "archive/2026-06-01-add-s-02", yaml("New two", [true]))
  change(h, "archive/2026-03-01-add-s-02", yaml("Mid two", [true]))
  change(h, "add-s-03", yaml("Three", [false]))

  const { body } = await get(h, `/api/projects/${KEY}/changes/add-s-03`)
  expect((body.series as { members: unknown[] }).members).toEqual([
    { ordinal: "01", id: "add-s-01", active: "add-s-01", archived: null, status: "not-started", done: 0, total: 1 },
    {
      ordinal: "02",
      id: "add-s-02",
      active: null,
      archived: "2026-06-01-add-s-02",
      status: "archived",
      done: null,
      total: null,
    },
    { ordinal: "03", id: "add-s-03", active: "add-s-03", archived: null, status: "not-started", done: 0, total: 1 },
  ])
})

test("unknown targets answer 404 with their error, encoded / and .. included", async () => {
  const h = home()
  change(h, "add-a", yaml("A", [false]))
  change(h, "archive/2026-01-01-add-b", yaml("B", [true]))
  change(h, "archive/undated-add-c", yaml("C", [true]))
  mkdirSync(join(h, "projects", "-q", "changes"), { recursive: true })

  const cases: [string, string][] = [
    ["/api/projects/-nope/changes", "unknown project"],
    ["/api/projects/-nope/changes/add-a", "unknown project"],
    ["/api/projects/-nope/changes/archive/2026-01-01-add-b", "unknown project"],
    [`/api/projects/${KEY}%2F..%2F-q/changes`, "unknown project"],
    ["/api/projects/%2E%2E%2F-q/changes", "unknown project"],
    [`/api/projects/..%2Fprojects%2F${KEY}/changes/add-a`, "unknown project"],
    [`/api/projects/${KEY}/changes/add-x`, "unknown change"],
    [`/api/projects/${KEY}/changes/archive`, "unknown change"],
    [`/api/projects/${KEY}/changes/%2E%2E%2Fadd-a`, "unknown change"],
    [`/api/projects/${KEY}/changes/archive%2F2026-01-01-add-b`, "unknown change"],
    [`/api/projects/${KEY}/changes/..%2F..%2F${KEY}%2Fchanges%2Fadd-a`, "unknown change"],
    [`/api/projects/${KEY}/changes/archive/2026-01-01-add-x`, "unknown archive folder"],
    [`/api/projects/${KEY}/changes/archive/undated-add-c`, "unknown archive folder"],
    [`/api/projects/${KEY}/changes/archive/%2E%2E%2F..%2Fadd-a`, "unknown archive folder"],
    [`/api/projects/${KEY}/changes/archive/..%2F..%2Fchanges%2Fadd-a`, "unknown archive folder"],
    [`/api/projects/${KEY}/changes/archive/2026-01-01-add-b%2F..%2F..%2Fadd-a`, "unknown archive folder"],
  ]
  for (const [path, error] of cases) {
    const { status, body } = await get(h, path)
    expect([path, status, body]).toEqual([path, 404, { error }])
  }
  // A segment that is only an encoded `..` is resolved by URL parsing before routing, so it never reaches a route.
  for (const path of [
    "/api/projects/%2E%2E/changes",
    `/api/projects/${KEY}/changes/%2E%2E`,
    `/api/projects/${KEY}/changes/archive/%2E%2E`,
  ]) {
    const { status, body } = await get(h, path)
    expect([path, status, body]).toEqual([path, 404, { error: "not found" }])
  }
})

test("the folder is written with ~ when under the user's home directory", () => {
  const me = join(sep, "home", "me")
  const change = [".theway", "projects", "-p", "changes", "add-a"]
  expect(tildePath(join(me, ...change), me)).toBe(join("~", ...change))
  expect(tildePath(me, me)).toBe("~")
  expect(tildePath(join(sep, "home", "media", "x"), me)).toBe(join(sep, "home", "media", "x"))
  expect(tildePath(join(sep, "srv", "theway", "x"), `${me}${sep}`)).toBe(join(sep, "srv", "theway", "x"))
  expect(tildePath(join(me, "x"), `${me}${sep}`)).toBe(join("~", "x"))
})
