/** Helpers shared by the test files. */
import { spawn } from "node:child_process"
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"

/** Writes `text` to `path`, creating its folders. */
export function put(path: string, text: string): void {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, text)
}

/** A string escaped for use inside a regular expression. */
export const escapeRegExp = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")

/** The theway binary the suites run: `THEWAY_BIN` when set and non-empty, else the release build in `cli/target`. */
export const THEWAY_BIN =
  process.env.THEWAY_BIN !== undefined && process.env.THEWAY_BIN !== ""
    ? process.env.THEWAY_BIN
    : join(
        import.meta.dirname,
        "..",
        "cli",
        "target",
        "release",
        process.platform === "win32" ? "theway.exe" : "theway",
      )

/** The physical path of `p`: the long-name form on Windows, where the project root and the folder walk use it. */
export const physical = (p: string): string => (process.platform === "win32" ? realpathSync.native(p) : realpathSync(p))

/** A request's headers: a header set to `undefined` is not sent. */
export type Headers = Record<string, string | undefined>

/** A running `theway dashboard` of the binary, for a test home. */
export type Dashboard = {
  url: string
  port: number
  token: string
  cwd: string
  /** A request to the dashboard with its own `Host`, plus `Origin` and `X-Theway-Token` on a write; `init.headers` overrides them. */
  request(path: string, init?: Omit<RequestInit, "headers"> & { headers?: Headers }): Promise<Response>
  /** The stderr lines written since the previous call (or since start), each without its `theway: ` prefix. */
  logged(): Promise<string[]>
  stop(): Promise<void>
}

/** The stop of each dashboard process the harness spawned and has not stopped yet, from its spawn on. */
const running = new Set<() => Promise<void>>()

/**
 * Starts `THEWAY_BIN dashboard --port 0` with `THEWAY_HOME=home`, no GIT_* variable, and as cwd `opts.cwd` when given,
 * else a fresh physical temporary folder outside the home (removed by `stop()`); resolves once it printed its URL and
 * its page gave the token. When it does not start, the process is stopped and the fresh folder removed before the error.
 */
export async function startDashboard(home: string, opts: { cwd?: string } = {}): Promise<Dashboard> {
  const fresh = opts.cwd === undefined ? physical(mkdtempSync(join(tmpdir(), "theway-cwd-"))) : null
  const cwd = opts.cwd ?? (fresh as string)
  const env: Record<string, string | undefined> = { ...process.env, THEWAY_HOME: home }
  for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k]
  const child = spawn(THEWAY_BIN, ["dashboard", "--port", "0"], { cwd, env, stdio: ["ignore", "pipe", "pipe"] })
  const lines: string[] = []
  let partial = ""
  let wake: () => void = () => {}
  let stdout = ""
  let exitCode: number | null | undefined
  child.stderr.setEncoding("utf-8")
  child.stderr.on("data", (d: string) => {
    const parts = (partial + d).split("\n")
    partial = parts.pop() as string
    lines.push(...parts.map((l) => l.replace(/\r$/, "")))
    wake()
  })
  child.stdout.setEncoding("utf-8")
  child.stdout.on("data", (d: string) => {
    stdout += d
    wake()
  })
  const exited = new Promise<void>((done) =>
    child.on("exit", (code) => {
      exitCode = code
      wake()
      done()
    }),
  )
  const stop = async (): Promise<void> => {
    running.delete(stop)
    if (exitCode === undefined) child.kill("SIGTERM")
    await exited
    if (fresh !== null) rmSync(fresh, { recursive: true, force: true })
  }
  running.add(stop)
  /** Resolves once `ready()` holds, or rejects when the process exited first. */
  const until = async (ready: () => boolean): Promise<void> => {
    while (!ready()) {
      if (exitCode !== undefined) throw new Error(`theway dashboard exited (${exitCode}): ${lines.join("\n")}`)
      await new Promise<void>((done) => (wake = done))
    }
  }
  let port = 0
  let token = ""
  const request: Dashboard["request"] = (path, init = {}) => {
    const method = (init.method ?? "GET").toUpperCase()
    const write = method !== "GET" && method !== "HEAD"
    const all: Headers = {
      Host: `127.0.0.1:${port}`,
      ...(write ? { Origin: `http://127.0.0.1:${port}`, "X-Theway-Token": token } : {}),
      ...init.headers,
    }
    const headers: Record<string, string> = {}
    for (const [k, v] of Object.entries(all)) if (v !== undefined) headers[k] = v
    return fetch(`http://127.0.0.1:${port}${path}`, { ...init, headers })
  }
  try {
    await until(() => stdout.includes("\n"))
    port = Number(/^theway dashboard: http:\/\/127\.0\.0\.1:(\d+)\/\n$/.exec(stdout)?.[1])
    const html = await (await request("/")).text()
    token = /<meta name="theway-token" content="([^"]*)">/.exec(html)?.[1] ?? ""
  } catch (e) {
    await stop()
    throw e
  }
  const url = `http://127.0.0.1:${port}/`
  let cursor = 0
  let sync = 0
  const dashboard: Dashboard = {
    url,
    port,
    token,
    cwd,
    request,
    async logged() {
      sync += 1
      const path = `/__harness-sync-${sync}`
      await (await request(path)).arrayBuffer()
      const mark = new RegExp(`^theway: GET ${escapeRegExp(path)} 404 \\d+ms$`)
      let at = -1
      await until(() => {
        at = lines.findIndex((l, i) => i >= cursor && mark.test(l))
        return at !== -1
      })
      const out = lines.slice(cursor, at).map((l) => l.replace(/^theway: /, ""))
      cursor = at + 1
      return out
    },
    stop,
  }
  return dashboard
}

/** The dashboards `dashboardOf` started, by home and cwd. */
const started = new Map<string, Promise<Dashboard>>()

/** The dashboard of `home` (and `opts.cwd`), started on first use. */
export function dashboardOf(home: string, opts: { cwd?: string } = {}): Promise<Dashboard> {
  const key = `${home}\0${opts.cwd ?? ""}`
  let d = started.get(key)
  if (d === undefined) {
    d = startDashboard(home, opts)
    started.set(key, d)
  }
  return d
}

/** Stops every dashboard the harness started; each suite awaits it first in its `afterEach`. */
export async function stopDashboards(): Promise<void> {
  const pending = [...started.values()]
  started.clear()
  await Promise.all([...running].map((stop) => stop()))
  await Promise.allSettled(pending)
}
