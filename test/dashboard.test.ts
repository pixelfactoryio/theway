import { afterEach, expect, test } from "bun:test"
import { spawn, spawnSync } from "node:child_process"
import {
  chmodSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { connect, createServer } from "node:net"
import { tmpdir } from "node:os"
import { basename, join, parse } from "node:path"
import { DashboardSettingsSchema } from "../src/dashboard/contract"
import { dashboardOf, stopDashboards, THEWAY_BIN } from "./helpers"

const REPO = join(import.meta.dirname, "..")
const VERSION = (JSON.parse(readFileSync(join(REPO, "package.json"), "utf8")) as { version: string }).version
const temps: string[] = []
const locked: string[] = []

/** The key of a project root: its path with every character outside `[A-Za-z0-9]` replaced by `-`. */
const keyOf = (root: string): string => root.replace(/[^A-Za-z0-9]/g, "-")

/** The physical path of `p`: the long-name form on Windows, where the project root and the folder walk use it. */
const physical = (p: string): string => (process.platform === "win32" ? realpathSync.native(p) : realpathSync(p))

function temp(): string {
  const dir = physical(mkdtempSync(join(tmpdir(), "theway-dash-")))
  temps.push(dir)
  return dir
}

afterEach(async () => {
  await stopDashboards()
  for (const d of locked.splice(0)) chmodSync(d, 0o755)
  for (const d of temps.splice(0)) rmSync(d, { recursive: true, force: true })
})

/** A project folder in `home` with one folder per active change, plus an archive. */
function project(home: string, key: string, active = 0): void {
  mkdirSync(join(home, "projects", key, "changes", "archive", "2026-01-01-old"), { recursive: true })
  for (let i = 0; i < active; i++) mkdirSync(join(home, "projects", key, "changes", `add-c${i}`), { recursive: true })
}

/** A request to the dashboard of `home`, with its own Host unless `host` is given. */
const get = async (home: string, path: string, host?: string) =>
  (await dashboardOf(home)).request(path, host === undefined ? {} : { headers: { Host: host } })

test("a Host other than 127.0.0.1:<port> or localhost:<port> gets 403 with the policy", async () => {
  const home = temp()
  const { port } = await dashboardOf(home)
  for (const host of ["evil.example:4870", `127.0.0.1:${port + 1}`, "localhost", "127.0.0.1"]) {
    const res = await get(home, "/api/projects", host)
    expect(res.status).toBe(403)
    expect(await res.json()).toEqual({ error: "forbidden host" })
    expect(res.headers.get("content-security-policy")).toContain("default-src 'none'")
  }
  expect((await get(home, "/", `localhost:${port}`)).status).toBe(200)
})

/** The security headers every response carries; the policy matched by `PAGE_CSP` on the page, `CSP` elsewhere. */
const SECURE = {
  "content-security-policy": "CSP",
  "cross-origin-opener-policy": "same-origin",
  "cross-origin-resource-policy": "same-origin",
  "origin-agent-cluster": "?1",
  "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff",
  "x-dns-prefetch-control": "off",
  "x-frame-options": "DENY",
  "x-permitted-cross-domain-policies": "none",
}

const PAGE_CSP =
  /^default-src 'none'; script-src 'self'; style-src 'self' 'nonce-[^']+'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'$/
const CSP =
  "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"

test("the response headers are the dashboard's security headers, per route", async () => {
  const home = temp()
  const json = "application/json; charset=utf-8"
  const cases: [string, string | undefined, Record<string, string>][] = [
    ["/", undefined, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" }],
    ["/app.js", undefined, { "content-type": "text/javascript; charset=utf-8" }],
    ["/api/projects", undefined, { "content-type": json, "cache-control": "no-store" }],
    // The Host guard runs before no-store.
    ["/api/projects", "evil.example", { "content-type": json }],
  ]
  const ignored = ["date", "connection", "keep-alive", "content-length", "transfer-encoding"]
  for (const [path, host, own] of cases) {
    const res = await get(home, path, host)
    await res.arrayBuffer()
    const headers: Record<string, string> = {}
    res.headers.forEach((value, name) => {
      if (!ignored.includes(name)) headers[name] = value
    })
    const csp = headers["content-security-policy"] ?? ""
    expect([path, host, path === "/" ? PAGE_CSP.test(csp) : csp === CSP]).toEqual([path, host, true])
    headers["content-security-policy"] = "CSP"
    expect([path, host, headers]).toEqual([path, host, { ...SECURE, ...own }])
  }
})

test("an unknown path gets 404 not found", async () => {
  const res = await get(temp(), "/nope")
  expect(res.status).toBe(404)
  expect(await res.json()).toEqual({ error: "not found" })
})

test("the change routes answer as an unknown route does, even for a listed project and change", async () => {
  const home = temp()
  project(home, "-p", 1)
  mkdirSync(join(home, "projects", "-p", "changes", "archive", "2026-01-01-old"), { recursive: true })
  const dashboard = await dashboardOf(home)
  const answer = async (method: string, path: string, body?: unknown) => {
    const res = await dashboard.request(path, {
      method,
      ...(body === undefined ? {} : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
    })
    return [res.status, await res.json()]
  }
  const file = { text: "x", base: null }
  for (const [method, path, body] of [
    ["GET", "/api/projects/-p/changes", undefined],
    ["GET", "/api/projects/-p/changes/archive/2026-01-01-old", undefined],
    ["GET", "/api/projects/-p/changes/add-c0", undefined],
    ["PUT", "/api/projects/-p/changes/add-c0/files/spec.md", file],
    ["POST", "/api/changes/check", { text: "x" }],
  ] as const) {
    const unknown = await answer(method, method === "GET" ? "/api/nope" : "/api/nope/x", body)
    expect([method, path, await answer(method, path, body)]).toEqual([method, path, unknown])
    expect([method, path, unknown]).toEqual([method, path, [404, { error: "not found" }]])
  }
  expect(readdirSync(join(home, "projects", "-p", "changes", "add-c0"))).toEqual([])
})

test("each request answered 400 or more logs one line with its undecoded path; a 2xx logs nothing", async () => {
  const home = temp()
  const dashboard = await dashboardOf(home)
  const at = (path: string, host?: string) =>
    dashboard.request(path, host === undefined ? {} : { headers: { Host: host } })

  expect((await at("/api/projects")).status).toBe(200)
  let lines = await dashboard.logged()
  expect(lines).toEqual([])

  expect((await at("/nope")).status).toBe(404)
  lines = await dashboard.logged()
  expect(lines).toHaveLength(1)
  expect(lines[0]).toMatch(/^GET \/nope 404 \d+ms$/)

  expect((await at("/%1B[2J")).status).toBe(404)
  lines = await dashboard.logged()
  expect(lines).toHaveLength(1)
  expect(lines[0]).toMatch(/^GET \/%1B\[2J 404 \d+ms$/)
  expect(lines[0]).not.toContain("\x1b")

  expect((await at("/", "example.com")).status).toBe(403)
  lines = await dashboard.logged()
  expect(lines).toHaveLength(1)
  expect(lines[0]).toMatch(/^GET \/ 403 \d+ms$/)

  const icon = await at("/favicon.ico")
  expect(icon.status).toBe(204)
  expect(await dashboard.logged()).toEqual([])
})

test("the page carries the policy, its nonce, the token and the version", async () => {
  const home = temp()
  const res = await get(home, "/")
  expect(res.headers.get("content-type")).toBe("text/html; charset=utf-8")
  const policy = res.headers.get("content-security-policy") ?? ""
  const directives = Object.fromEntries(
    policy.split(";").map((d) => {
      const [name, ...values] = d.trim().split(/\s+/)
      return [name, values.join(" ")]
    }),
  )
  for (const name of ["script-src", "font-src", "img-src", "connect-src"]) expect(directives[name]).toBe("'self'")
  const nonce = /^'self' 'nonce-([^']+)'$/.exec(directives["style-src"] ?? "")?.[1]
  expect(nonce).toBeDefined()
  const html = await res.text()
  expect(html).toContain(`<meta name="theway-nonce" content="${nonce}">`)
  expect(html).toContain(`<meta name="theway-token" content="${(await dashboardOf(home)).token}">`)
  expect(html).toContain(`<meta name="theway-version" content="${VERSION}">`)
  expect(html).toContain('<script type="module" src="/app.js"></script>')
  expect(html).toContain('<link rel="stylesheet" href="/app.css">')
  const again = (await get(temp(), "/")).headers.get("content-security-policy")
  expect(again).not.toBe(policy)
})

test("the page and the stylesheet load nothing from another host", async () => {
  const home = temp()
  const html = await (await get(home, "/")).text()
  const refs = [...html.matchAll(/\s(?:src|href)="([^"]*)"/g)].map((m) => m[1] as string)
  expect(refs.length).toBeGreaterThan(0)
  const css = await (await get(home, "/app.css")).text()
  const targets = [
    ...[...css.matchAll(/url\(\s*["']?([^"')]*)/g)].map((m) => m[1] as string),
    ...[...css.matchAll(/@import\s+(?:url\()?\s*["']?([^"');\s]*)/g)].map((m) => m[1] as string),
  ]
  expect(targets).toContain("/fonts/geist-mono.woff2")
  expect(targets).toContain("/fonts/inter.woff2")
  const foreign = [...refs, ...targets].filter((r) => /^(?:[a-z]+:)?\/\//i.test(r))
  expect(foreign).toEqual([])
})

test("the assets are served with their types and the fonts are the packages' files", async () => {
  const home = temp()
  const types = {
    "/app.js": "text/javascript; charset=utf-8",
    "/app.css": "text/css; charset=utf-8",
    "/fonts/geist-mono.woff2": "font/woff2",
    "/fonts/inter.woff2": "font/woff2",
  }
  for (const [path, type] of Object.entries(types)) {
    const res = await get(home, path)
    expect([path, res.status, res.headers.get("content-type")]).toEqual([path, 200, type])
  }
  for (const [path, file] of [
    ["/fonts/geist-mono.woff2", "geist-mono/files/geist-mono-latin-wght-normal.woff2"],
    ["/fonts/inter.woff2", "inter/files/inter-latin-wght-normal.woff2"],
  ] as const) {
    const bytes = Buffer.from(await (await get(home, path)).arrayBuffer())
    expect(bytes.equals(readFileSync(join(REPO, "node_modules", "@fontsource-variable", file)))).toBe(true)
  }
})

/** A unicode-range as a sorted list of `[start, end]`, whatever its notation (`U+0000-00FF` or the minified `U+??`). */
function ranges(text: string): string {
  return text
    .split(",")
    .map((r) => {
      const v = r.trim().replace(/^U\+/i, "")
      if (v.includes("?")) return [parseInt(v.replace(/\?/g, "0"), 16), parseInt(v.replace(/\?/g, "F"), 16)]
      const [a, b = a] = v.split("-")
      return [parseInt(a as string, 16), parseInt(b as string, 16)]
    })
    .map(([a, b]) => `${a}-${b}`)
    .sort()
    .join(",")
}

test("/app.css holds the interface and code fonts' @font-face rules, and only them", async () => {
  const css = await (await get(temp(), "/app.css")).text()
  const faces = [...css.matchAll(/@font-face\s*\{([^}]*)\}/g)].map((m) => m[1] as string)
  const prop = (face: string, name: string) => new RegExp(`${name}:\\s*([^;]+)`).exec(face)?.[1]?.trim() ?? ""
  const expected = [
    { family: "Geist Mono Variable", url: "/fonts/geist-mono.woff2", weight: "100 900", pkg: "geist-mono" },
    { family: "Inter Variable", url: "/fonts/inter.woff2", weight: "100 900", pkg: "inter" },
  ]
  expect(faces).toHaveLength(expected.length)
  for (const e of expected) {
    const face = faces.find((f) => prop(f, "font-family").replace(/['"]/g, "") === e.family)
    expect(face).toBeDefined()
    const f = face as string
    expect(prop(f, "src").replace(/\s+/g, "").replace(/['"]/g, "")).toBe(`url(${e.url})format(woff2-variations)`)
    expect(prop(f, "font-weight")).toBe(e.weight)
    expect(prop(f, "font-style")).toBe("normal")
    expect(prop(f, "font-display")).toBe("swap")
    const index = readFileSync(join(REPO, "node_modules", "@fontsource-variable", e.pkg, "index.css"), "utf-8")
    const latin = /latin-wght-normal \*\/\s*@font-face\s*\{([^}]*)\}/.exec(index)?.[1] as string
    expect(ranges(prop(f, "unicode-range"))).toBe(ranges(prop(latin, "unicode-range")))
  }
})

test("GET /api/projects lists the projects by key with their label, folder and start, and no change count", async () => {
  const home = temp()
  const work = temp()
  // The folder name is the label.
  const theway = join(work, "code", "theway")
  // `a-b` matches first and ends before the key is used up: the label comes from the backtrack to `a`.
  mkdirSync(join(work, "a-b"), { recursive: true })
  const deep = join(work, "a", "b", "c-d")
  // Two projects of one folder name, and a key no folder has.
  const one = join(work, "x", "app")
  const two = join(work, "y", "app")
  for (const dir of [theway, deep, one, two]) mkdirSync(dir, { recursive: true })
  const keys = [keyOf(theway), keyOf(deep), keyOf(one), keyOf(two), keyOf(`${work}/gone/nowhere`)]
  keys.forEach((key, i) => project(home, key, i))
  mkdirSync(join(home, "projects", ".hidden"), { recursive: true })
  mkdirSync(join(home, "projects", "not_a_key"), { recursive: true })

  // Started in `theway`: its key is the start project, and its root is recorded.
  const res = await (await dashboardOf(home, { cwd: theway })).request("/api/projects")
  expect(res.headers.get("content-type")).toBe("application/json; charset=utf-8")
  const body = (await res.json()) as {
    projects: { key: string; label: string; path: string | null }[]
    start: string | null
  }
  const prefix = `${keyOf(work)}-`
  // The folder of each key; none for the key no folder has.
  const folders = new Map<string, string | null>([
    [keyOf(theway), theway],
    [keyOf(deep), deep],
    [keyOf(one), one],
    [keyOf(two), two],
    [keyOf(`${work}/gone/nowhere`), null],
  ])
  expect(body.start).toBe(keyOf(theway))
  // Each project holds `i` active changes: none is counted.
  expect(body.projects).toEqual(
    [...keys]
      .sort((a, b) => (a < b ? -1 : 1))
      .map((key) => ({
        key,
        label: key === keyOf(theway) ? "theway" : key === keyOf(deep) ? "c-d" : key.slice(prefix.length),
        path: folders.get(key) ?? null,
      })),
  )

  // Read on every request; a start the home does not have is null.
  project(home, "-added", 0)
  const next = (await (await get(home, "/api/projects")).json()) as typeof body
  expect(next.start).toBeNull()
  expect(next.projects.map((p) => p.key)).toContain("-added")
})

test("GET /api/projects returns the recorded root as path when the root file names a folder", async () => {
  const home = temp()
  const work = temp()
  // `a-b` is what the folder walk finds for the key; the record names `a.b`.
  const walked = join(work, "x", "a-b")
  const recorded = join(work, "x", "a.b")
  for (const dir of [walked, recorded]) mkdirSync(dir, { recursive: true })
  const key = keyOf(recorded)
  project(home, key, 0)
  writeFileSync(join(home, "projects", key, "root"), `${recorded}\n`)
  const body = (await (await get(home, "/api/projects")).json()) as {
    projects: { key: string; label: string; path: string | null }[]
  }
  expect(body.projects).toEqual([{ key, label: "a.b", path: recorded }])
})

test("GET /api/projects lists a project whose recorded root is a drive or filesystem root with no path", async () => {
  const home = temp()
  const root = parse(tmpdir()).root
  const key = keyOf(root)
  project(home, key, 0)
  writeFileSync(join(home, "projects", key, "root"), `${root}\n`)
  const body = (await (await get(home, "/api/projects")).json()) as {
    projects: { key: string; label: string; path: string | null }[]
  }
  expect(body.projects).toEqual([{ key, label: key, path: null }])
})

test("one project's fallback label is its key without the leading -", async () => {
  const home = temp()
  project(home, "-no-such-folder-anywhere", 0)
  const body = (await (await get(home, "/api/projects")).json()) as { projects: { label: string }[] }
  expect(body.projects.map((p) => p.label)).toEqual(["no-such-folder-anywhere"])
})

const EMPTY_SETTINGS = { pinned: [], groups: [], dismissed: [] }

/** A `PUT /api/dashboard` with this server's Origin, the token and a JSON body. */
const putSettings = async (home: string, body: unknown) =>
  (await dashboardOf(home)).request("/api/dashboard", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: typeof body === "string" ? body : JSON.stringify(body),
  })

const SETTINGS = {
  pinned: ["project:-a", "group:work"],
  groups: [{ id: "work", name: "  Work  ", projects: ["-a", "-b"] }],
  dismissed: ["suggest:-a,-b"],
}

test("GET /api/dashboard with no dashboard.json answers the empty settings", async () => {
  const home = temp()
  const res = await get(home, "/api/dashboard")
  expect(res.status).toBe(200)
  expect(res.headers.get("content-type")).toBe("application/json; charset=utf-8")
  expect(await res.json()).toEqual(EMPTY_SETTINGS)
  expect((await get(home, "/api/dashboard", "evil.example:4870")).status).toBe(403)
})

test("PUT /api/dashboard saves the settings, names trimmed, and GET reads them back", async () => {
  const home = temp()
  const saved = { ...SETTINGS, groups: [{ id: "work", name: "Work", projects: ["-a", "-b"] }] }
  expect(DashboardSettingsSchema.parse(SETTINGS)).toEqual(saved)
  const res = await putSettings(home, SETTINGS)
  expect([res.status, await res.json()]).toEqual([200, saved])
  expect(await (await get(home, "/api/dashboard")).json()).toEqual(saved)
  const empty = await putSettings(home, EMPTY_SETTINGS)
  expect([empty.status, await empty.json()]).toEqual([200, EMPTY_SETTINGS])
  expect(await (await get(home, "/api/dashboard")).json()).toEqual(EMPTY_SETTINGS)
})

test("PUT /api/dashboard refuses a body that breaks a rule of the schema with 400 and writes nothing", async () => {
  const home = temp()
  const group = (id: string, projects: string[]) => ({ id, name: id, projects })
  const invalid: [string, unknown][] = [
    ["unknown field", { ...SETTINGS, extra: true }],
    ["unknown group field", { ...SETTINGS, groups: [{ ...group("g", []), color: "red" }] }],
    ["project in two groups", { ...SETTINGS, groups: [group("a", ["-a"]), group("b", ["-b", "-a"])] }],
    ["recent, a removed field", { ...SETTINGS, recent: [] }],
    ["pinned over 50", { ...SETTINGS, pinned: Array.from({ length: 51 }, (_, i) => `project:-p${i}`) }],
    ["groups over 50", { ...SETTINGS, groups: Array.from({ length: 51 }, (_, i) => group(`g${i}`, [])) }],
    ["dismissed over 200", { ...SETTINGS, dismissed: Array.from({ length: 201 }, (_, i) => `s${i}`) }],
    ["blank name", { ...SETTINGS, groups: [{ ...group("g", []), name: "   " }] }],
    ["name over 80", { ...SETTINGS, groups: [{ ...group("g", []), name: "n".repeat(81) }] }],
    ["id over 80", { ...SETTINGS, groups: [group("g".repeat(81), [])] }],
    ["empty id", { ...SETTINGS, groups: [group("", [])] }],
    ["duplicate group id", { ...SETTINGS, groups: [group("g", ["-a"]), group("g", ["-b"])] }],
    ["duplicate pinned id", { ...SETTINGS, pinned: ["project:-a", "project:-a"] }],
    ["entry of no kind", { ...SETTINGS, pinned: ["-a"] }],
    ["entry id over 80 UTF-16 units", { ...SETTINGS, pinned: [`group:${"\u{1F600}".repeat(41)}`] }],
    ["missing field", { pinned: [], groups: [] }],
    ["wrong type", { ...SETTINGS, dismissed: [1] }],
    ["array body", []],
  ]
  for (const [name, body] of invalid) {
    expect([name, DashboardSettingsSchema.safeParse(body).success]).toEqual([name, false])
    const res = await putSettings(home, body)
    expect([name, res.status, await res.json()]).toEqual([name, 400, { error: "invalid body" }])
  }
  const res = await putSettings(home, "{not json")
  expect([res.status, await res.json()]).toEqual([400, { error: "invalid body" }])
  expect(readdirSync(home)).toEqual([])
})

test("PUT /api/dashboard takes a group entry whose id is 80 UTF-16 units", async () => {
  const home = temp()
  const body = { ...EMPTY_SETTINGS, pinned: [`group:${"\u{1F600}".repeat(40)}`] }
  expect(DashboardSettingsSchema.safeParse(body).success).toBe(true)
  const res = await putSettings(home, body)
  expect([res.status, await res.json()]).toEqual([200, body])
})

test("a dashboard.json that is not JSON or breaks a rule reads as the empty settings, with a warning", async () => {
  const home = temp()
  const path = join(home, "dashboard.json")
  const dashboard = await dashboardOf(home)
  // A file that still holds `recent` breaks the schema too.
  for (const text of ["{not json", JSON.stringify({ ...SETTINGS, recent: ["project:-a"] })]) {
    writeFileSync(path, text)
    const res = await get(home, "/api/dashboard")
    expect([res.status, await res.json()]).toEqual([200, EMPTY_SETTINGS])
    expect(await dashboard.logged()).toEqual([
      `warning: ${path} is not valid dashboard settings; the sidebar starts empty`,
    ])
  }
})

test("PUT /api/dashboard writes the whole file and leaves no temporary file", async () => {
  const home = temp()
  writeFileSync(join(home, "dashboard.json"), JSON.stringify({ ...EMPTY_SETTINGS, dismissed: ["old"] }))
  expect((await putSettings(home, SETTINGS)).status).toBe(200)
  expect(readdirSync(home)).toEqual(["dashboard.json"])
  const saved = JSON.parse(readFileSync(join(home, "dashboard.json"), "utf-8")) as unknown
  expect(saved).toEqual(DashboardSettingsSchema.parse(SETTINGS))
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "a project whose path holds an unreadable directory gets the fallback label",
  async () => {
    const home = temp()
    const work = temp()
    const inside = join(work, "locked", "proj")
    mkdirSync(inside, { recursive: true })
    const other = join(work, "open", "svc")
    mkdirSync(other, { recursive: true })
    // An unreadable sibling on the way does not hide the readable project.
    mkdirSync(join(work, "sealed"))
    chmodSync(join(work, "locked"), 0o311)
    chmodSync(join(work, "sealed"), 0o000)
    locked.push(join(work, "locked"), join(work, "sealed"))
    project(home, keyOf(inside), 0)
    project(home, keyOf(other), 0)
    const body = (await (await get(home, "/api/projects")).json()) as { projects: { key: string; label: string }[] }
    const label = (key: string) => body.projects.find((p) => p.key === key)?.label
    expect(label(keyOf(inside))).toBe("locked-proj")
    expect(label(keyOf(other))).toBe("svc")
  },
)

/** Starts `theway dashboard` with `args`; resolves once it printed a line or exited. */
function start(home: string, ...args: string[]) {
  const child = spawn(THEWAY_BIN, ["dashboard", ...args], {
    env: { ...process.env, THEWAY_HOME: home },
    stdio: ["ignore", "pipe", "pipe"],
  })
  let stdout = ""
  let stderr = ""
  child.stdout.on("data", (d) => (stdout += d))
  child.stderr.on("data", (d) => (stderr += d))
  const exited = new Promise<number | null>((done) => child.on("exit", (code) => done(code)))
  const ready = new Promise<void>((done) => {
    const check = () => (stdout.includes("\n") || stderr.includes("\n") ? done() : undefined)
    child.stdout.on("data", check)
    child.stderr.on("data", check)
    child.on("exit", () => done())
  })
  return { child, exited, ready, out: () => stdout, err: () => stderr }
}

test("dashboard --port 0 prints the bound address, serves, and exits 0 on SIGTERM and on SIGINT", async () => {
  for (const signal of ["SIGTERM", "SIGINT"] as const) {
    const run = start(temp(), "--port", "0")
    await run.ready
    const port = /^theway dashboard: http:\/\/127\.0\.0\.1:(\d+)\/\n$/.exec(run.out())?.[1]
    expect([signal, port !== undefined, run.err()]).toEqual([signal, true, ""])
    const res = await fetch(`http://127.0.0.1:${port}/api/projects`)
    expect(await res.json()).toEqual({ projects: [], start: null })
    run.child.kill(signal)
    // Windows terminates the child on a signal: no exit code.
    const code = await run.exited
    if (process.platform !== "win32") expect([signal, code]).toEqual([signal, 0])
  }
})

test("a signal stops the dashboard within its deadline while a client holds a half-sent request", async () => {
  const run = start(temp(), "--port", "0")
  await run.ready
  const port = Number(/^theway dashboard: http:\/\/127\.0\.0\.1:(\d+)\/\n$/.exec(run.out())?.[1])
  const socket = connect(port, "127.0.0.1")
  await new Promise<void>((done) => socket.on("connect", () => done()))
  // The request line alone: the server waits for the rest of the request.
  socket.write("GET / HTTP/1.1\r\n")
  await new Promise((done) => setTimeout(done, 100))
  const sent = Date.now()
  run.child.kill("SIGTERM")
  // Windows terminates the child on a signal: no exit code.
  const code = await run.exited
  socket.destroy()
  expect(Date.now() - sent).toBeLessThan(3000)
  if (process.platform !== "win32") expect(code).toBe(0)
})

test("dashboard whose derived key is claimed by another root warns and has no start project", async () => {
  const work = physical(temp())
  const first = join(work, "x", "a-b")
  const second = join(work, "x", "a", "b")
  for (const dir of [first, second]) mkdirSync(dir, { recursive: true })
  const home = temp()
  const key = keyOf(first)
  mkdirSync(join(home, "projects", key), { recursive: true })
  writeFileSync(join(home, "projects", key, "root"), `${first}\n`)
  const env: Record<string, string | undefined> = { ...process.env, THEWAY_HOME: home }
  for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k]
  const child = spawn(THEWAY_BIN, ["dashboard", "--port", "0"], {
    cwd: second,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  })
  let stdout = ""
  let stderr = ""
  child.stderr.on("data", (d) => (stderr += d))
  const exited = new Promise<number | null>((done) => child.on("exit", (code) => done(code)))
  await new Promise<void>((done) => {
    child.stdout.on("data", (d) => {
      stdout += d
      if (stdout.includes("\n")) done()
    })
    child.on("exit", () => done())
  })
  expect(stderr).toBe(
    `theway: warning: project key ${key} is used by ${first}; the dashboard has no start project for ${second}\n`,
  )
  const port = /^theway dashboard: http:\/\/127\.0\.0\.1:(\d+)\/\n$/.exec(stdout)?.[1]
  const body = (await (await fetch(`http://127.0.0.1:${port}/api/projects`)).json()) as {
    projects: { key: string }[]
    start: string | null
  }
  expect(body.start).toBeNull()
  expect(body.projects.map((p) => p.key)).toEqual([key])
  child.kill("SIGTERM")
  // Windows terminates the child on a signal: no exit code.
  const code = await exited
  if (process.platform !== "win32") expect(code).toBe(0)
})

test("dashboard defaults to port 4870", async () => {
  const child = spawn(THEWAY_BIN, ["dashboard"], {
    cwd: temp(),
    env: { ...process.env, THEWAY_HOME: temp() },
    stdio: ["ignore", "pipe", "pipe"],
  })
  let stdout = ""
  let stderr = ""
  const exited = new Promise<void>((done) => child.on("exit", () => done()))
  try {
    await new Promise<void>((done) => {
      const check = () => (stdout.includes("\n") || stderr.includes("\n") ? done() : undefined)
      child.stdout.on("data", (d) => {
        stdout += d
        check()
      })
      child.stderr.on("data", (d) => {
        stderr += d
        check()
      })
      child.on("exit", () => done())
    })
    // Either it serves on 4870, or 4870 is taken on this machine and it says so.
    const served = stdout === "theway dashboard: http://127.0.0.1:4870/\n"
    const taken = stderr === "theway: port 4870 is in use; pass --port <n>\n"
    expect([stdout, stderr, served || taken]).toEqual([stdout, stderr, true])
  } finally {
    child.kill("SIGTERM")
    await exited
  }
})

test("dashboard rejects a port that is not an integer from 0 to 65535", () => {
  for (const value of ["65536", "-1", "abc", "1.5", "", "+80"]) {
    const res = spawnSync(THEWAY_BIN, ["dashboard", "--port", value], {
      encoding: "utf-8",
      env: { ...process.env, THEWAY_HOME: temp() },
    })
    expect([value, res.status, res.stdout]).toEqual([value, 1, ""])
    expect(res.stderr).toContain(`invalid value '${value}' for '--port <n>'`)
    expect(res.stderr).toContain("must be an integer from 0 to 65535")
  }
})

test("dashboard on a port in use prints the message to stderr and exits 1", async () => {
  const blocker = createServer()
  await new Promise<void>((done) => blocker.listen(0, "127.0.0.1", () => done()))
  const port = (blocker.address() as { port: number }).port
  try {
    const run = start(temp(), "--port", String(port))
    expect(await run.exited).toBe(1)
    expect([run.out(), run.err()]).toEqual(["", `theway: port ${port} is in use; pass --port <n>\n`])
  } finally {
    blocker.close()
  }
})

test("the built CLI serves the page with no file beside it", async () => {
  const dir = temp()
  const copy = join(dir, basename(THEWAY_BIN))
  copyFileSync(THEWAY_BIN, copy)
  const child = spawn(copy, ["dashboard", "--port", "0"], {
    cwd: dir,
    env: { ...process.env, THEWAY_HOME: temp() },
    stdio: ["ignore", "pipe", "pipe"],
  })
  const line = await new Promise<string>((done) => child.stdout.on("data", (d) => done(String(d))))
  const url = /http:\/\/127\.0\.0\.1:\d+\//.exec(line)?.[0] as string
  for (const path of ["", "app.js", "app.css", "fonts/geist-mono.woff2", "fonts/inter.woff2"]) {
    expect([path, (await fetch(url + path)).status]).toEqual([path, 200])
  }
  child.kill("SIGTERM")
  await new Promise((done) => child.on("exit", done))
})

test("the build writes the fonts' licences", () => {
  for (const name of ["geist-mono-OFL.txt", "inter-OFL.txt"]) {
    expect(readFileSync(join(REPO, "dist", "licenses", name), "utf-8")).toContain("SIL OPEN FONT LICENSE")
  }
})
