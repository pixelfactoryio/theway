/**
 * The dashboard's HTTP app: the Content-Security-Policy with a style nonce, the Host guard, the write guard, the page
 * and its embedded assets, the read API over the home, the check and write routes of workflow and prompt files, the
 * save route of a change's files, and the read and write routes of the sidebar's settings.
 */
import { createHash, timingSafeEqual } from "node:crypto"
import { type Context, Hono } from "hono"
import { bodyLimit } from "hono/body-limit"
import { NONCE, secureHeaders } from "hono/secure-headers"
import css from "./generated/app.css.txt" with { type: "text" }
import js from "./generated/app.js.txt" with { type: "text" }
import geistMono from "./generated/geist-mono.woff2.txt" with { type: "text" }
import inter from "./generated/inter.woff2.txt" with { type: "text" }
import { version } from "../../package.json" with { type: "json" }
import { fileStore } from "../core/store/files"
import { escaped } from "../core/text"
import { changeDetail, datedArchives, listChanges } from "./changes"
import { type DashboardContext, knownProject, UNKNOWN_PROJECT } from "./context"
import type { ProjectList } from "./contract"
import { changeTextErrors } from "../core/change-text"
import { checkDraft, editWorkflow, listPrompts, listWorkflows, promptFile, workflowFile } from "./files"
import { emptyText } from "./new-file-text"
import { workflowEditOf } from "./workflow/view"
import { projects } from "./projects"
import {
  type Answer,
  listVersions,
  readSettings,
  readVersion,
  restoreVersion,
  settingsOf,
  writeChangeFile,
  writeFile,
  writeSettings,
} from "./write"

/** The context variable hono's secure-headers middleware keeps the response's nonce in. */
type Env = { Variables: { secureHeadersNonce?: string } }

const JSON_TYPE = "application/json; charset=utf-8"

/** The code font, embedded as base64 text and decoded once. */
const GEIST_MONO = Uint8Array.from(Buffer.from(geistMono, "base64"))

/** The interface font, embedded as base64 text and decoded once. */
const INTER = Uint8Array.from(Buffer.from(inter, "base64"))

/** The largest body a write route takes, in bytes. */
export const MAX_BODY = 1048576

/** Whether two strings are equal, compared in constant time over their SHA-256. */
const sameSecret = (a: string, b: string): boolean =>
  timingSafeEqual(createHash("sha256").update(a).digest(), createHash("sha256").update(b).digest())

/** A JSON body's fields, each of its expected type: `string`, `string?` (a string or `null`); `null` when one is not. */
function fields<T extends Record<string, "string" | "string?">>(
  body: unknown,
  spec: T,
): { [K in keyof T]: T[K] extends "string" ? string : string | null } | null {
  if (body === null || typeof body !== "object" || Array.isArray(body)) return null
  const out: Record<string, unknown> = {}
  for (const [key, type] of Object.entries(spec)) {
    const v = (body as Record<string, unknown>)[key]
    if (!(typeof v === "string" || (type === "string?" && v === null))) return null
    out[key] = v
  }
  return out as { [K in keyof T]: T[K] extends "string" ? string : string | null }
}

const escapeAttr = (v: string): string => v.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;")

/** The page: the app's script and stylesheet, the response's style nonce, the write token and theway's version. */
function page(nonce: string, token: string): string {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="theway-nonce" content="${escapeAttr(nonce)}">
<meta name="theway-token" content="${escapeAttr(token)}">
<meta name="theway-version" content="${escapeAttr(version)}">
<title>theway</title>
<link rel="stylesheet" href="/app.css">
<script type="module" src="/app.js"></script>
</head>
<body>
<div id="root"></div>
</body>
</html>
`
}

/**
 * The app for the home `home`. `port` is read on every request, since with port 0 it is known only once listening;
 * `startKey` is the key of the project the command was started in; `token` is the process's write token; `log` receives
 * one line for each request answered with a status of 400 or more.
 */
export function createApp(
  home: string,
  port: () => number,
  startKey: string,
  token: string,
  log: (message: string) => void = () => {},
): Hono<Env> {
  const app = new Hono<Env>()
  const ctx: DashboardContext = { home, store: fileStore(home) }
  const json = (status: number, body: unknown): Response =>
    new Response(JSON.stringify(body), { status, headers: { "Content-Type": JSON_TYPE } })
  const reply = (a: Answer<unknown>): Response => json(a.status, a.body)
  /** This server's own hosts, `<loopback name>:<port>`, and the bare names on port 80. */
  const loopback = (): string[] => {
    const p = port()
    return [`127.0.0.1:${p}`, `localhost:${p}`, ...(p === 80 ? ["127.0.0.1", "localhost"] : [])]
  }

  // First, so it sees every final status, the guards' and onError's included. The path is the URL's own, still
  // percent-encoded, so no control character reaches the terminal; the query string is left out.
  app.use("*", async (c, next) => {
    const start = performance.now()
    await next()
    if (c.res.status >= 400)
      log(`${c.req.method} ${new URL(c.req.url).pathname} ${c.res.status} ${Math.round(performance.now() - start)}ms`)
  })
  app.use(
    "*",
    secureHeaders({
      contentSecurityPolicy: {
        defaultSrc: ["'none'"],
        scriptSrc: ["'self'"],
        styleSrc: ["'self'", NONCE],
        imgSrc: ["'self'"],
        fontSrc: ["'self'"],
        connectSrc: ["'self'"],
        baseUri: ["'none'"],
        formAction: ["'none'"],
        frameAncestors: ["'none'"],
      },
      referrerPolicy: "no-referrer",
      strictTransportSecurity: false,
    }),
  )
  // DNS-rebinding defence: only the loopback names of this server's own port. On port 80 a browser omits the port
  // from the Host header (RFC 9110, 7.2), so the bare loopback names pass there, and only there.
  app.use("*", async (c, next) => {
    const host = (c.req.header("host") ?? "").toLowerCase()
    if (!loopback().includes(host)) {
      c.res = json(403, { error: "forbidden host" })
      return
    }
    await next()
  })
  app.use("/api/*", async (c, next) => {
    await next()
    c.res.headers.set("Cache-Control", "no-store")
  })
  // Write guard, on every request that is not a read: this server's own Origin and the process token (the same answer
  // for either), a JSON media type, then a bounded body.
  app.use("*", async (c, next) => {
    if (c.req.method === "GET" || c.req.method === "HEAD") return next()
    const origin = c.req.header("origin") ?? ""
    const given = c.req.header("x-theway-token")
    if (!loopback().some((h) => origin === `http://${h}`) || given === undefined || !sameSecret(given, token))
      return json(403, { error: "forbidden" })
    const media = (c.req.header("content-type") ?? "").split(";")[0]?.trim().toLowerCase()
    if (media !== "application/json") return json(415, { error: "unsupported media type" })
    return next()
  })
  app.use("*", async (c, next) => {
    if (c.req.method === "GET" || c.req.method === "HEAD") return next()
    return bodyLimit({ maxSize: MAX_BODY, onError: () => json(413, { error: "body too large" }) })(c, next)
  })

  app.get("/", (c) =>
    c.body(page(c.get("secureHeadersNonce") ?? "", token), 200, {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "no-store",
    }),
  )
  app.get("/app.js", (c) => c.body(js, 200, { "Content-Type": "text/javascript; charset=utf-8" }))
  app.get("/app.css", (c) => c.body(css, 200, { "Content-Type": "text/css; charset=utf-8" }))
  app.get("/fonts/geist-mono.woff2", (c) => c.body(GEIST_MONO, 200, { "Content-Type": "font/woff2" }))
  app.get("/fonts/inter.woff2", (c) => c.body(INTER, 200, { "Content-Type": "font/woff2" }))
  // The page declares no icon: a browser's own request for one gets an empty answer, not a 404.
  app.get("/favicon.ico", () => new Response(null, { status: 204 }))

  app.get("/api/projects", () => {
    const list = projects(ctx)
    const body: ProjectList = { projects: list, start: list.some((p) => p.key === startKey) ? startKey : null }
    return json(200, body)
  })

  // Route parameters arrive decoded (`%2F` is `/`), so each is checked against the names the store lists before it is
  // passed to the store.
  app.get("/api/projects/:key/changes", (c) => {
    const key = c.req.param("key")
    if (!knownProject(ctx, key)) return reply(UNKNOWN_PROJECT)
    return json(200, listChanges(ctx, key))
  })
  app.get("/api/projects/:key/changes/archive/:dir", (c) => {
    const key = c.req.param("key")
    if (!knownProject(ctx, key)) return reply(UNKNOWN_PROJECT)
    const ref = c.req.param("dir")
    const archive = datedArchives(ctx, key).find((e) => e.ref === ref)
    if (archive === undefined) return json(404, { error: "unknown archive folder" })
    return json(200, changeDetail(ctx, key, archive.id, archive))
  })
  app.get("/api/projects/:key/changes/:id", (c) => {
    const key = c.req.param("key")
    if (!knownProject(ctx, key)) return reply(UNKNOWN_PROJECT)
    const id = c.req.param("id")
    if (!ctx.store.activeIds(key).includes(id)) return json(404, { error: "unknown change" })
    return json(200, changeDetail(ctx, key, id))
  })

  app.get("/api/workflows", () => json(200, listWorkflows(ctx)))
  app.get("/api/prompts", () => json(200, listPrompts(ctx)))
  // Each file route serves only the file in its own folder: the global one, or the project's own (never the global one).
  app.get("/api/workflows/global/:name", (c) => reply(workflowFile(ctx, null, c.req.param("name"))))
  app.get("/api/workflows/projects/:key/:name", (c) =>
    reply(workflowFile(ctx, c.req.param("key"), c.req.param("name"))),
  )
  app.get("/api/prompts/global/:name", (c) => reply(promptFile(ctx, null, c.req.param("name"))))
  app.get("/api/prompts/projects/:key/:name", (c) => reply(promptFile(ctx, c.req.param("key"), c.req.param("name"))))

  // The check and write routes. A body that is not JSON, or misses a field or has one of the wrong type, gets 400.
  const invalid = (): Response => json(400, { error: "invalid body" })
  const body = async (c: Context<Env>): Promise<unknown> => {
    try {
      return await c.req.json()
    } catch {
      return undefined
    }
  }
  app.post("/api/check", async (c) => {
    const f = fields(await body(c), { kind: "string", project: "string?", name: "string", text: "string" })
    if (f === null || (f.kind !== "workflows" && f.kind !== "prompts")) return invalid()
    return reply(checkDraft(ctx, f.kind, f.project, f.name, f.text))
  })
  app.post("/api/workflows/edit", async (c) => {
    const b = await body(c)
    const f = fields(b, { project: "string?", name: "string", text: "string" })
    const edit = workflowEditOf((b as { edit?: unknown } | undefined)?.edit)
    if (f === null || edit === null) return invalid()
    return reply(editWorkflow(ctx, f.project, f.name, f.text, edit))
  })
  app.post("/api/new-file-text", async (c) => {
    const f = fields(await body(c), { kind: "string", description: "string" })
    if (f === null || (f.kind !== "workflows" && f.kind !== "prompts")) return invalid()
    return json(200, { text: emptyText(f.kind, f.description) })
  })
  app.post("/api/changes/check", async (c) => {
    const f = fields(await body(c), { text: "string" })
    if (f === null) return invalid()
    return json(200, { errors: changeTextErrors(f.text) })
  })
  for (const kind of ["workflows", "prompts"] as const) {
    for (const [scope, projectOfParams] of [
      ["global/:name", () => null],
      ["projects/:key/:name", (c: Context<Env>) => c.req.param("key") as string],
    ] as const) {
      const route = `/api/${kind}/${scope}`
      const at = (c: Context<Env>) => ({ project: projectOfParams(c), name: c.req.param("name") as string })
      app.put(route, async (c) => {
        const f = fields(await body(c), { text: "string", base: "string?" })
        if (f === null) return invalid()
        const { project, name } = at(c)
        return reply(writeFile(ctx, kind, project, name, f.text, f.base))
      })
      app.get(`${route}/history`, (c) => {
        const { project, name } = at(c)
        return reply(listVersions(ctx, kind, project, name))
      })
      app.get(`${route}/history/:id`, (c) => {
        const { project, name } = at(c)
        return reply(readVersion(ctx, kind, project, name, c.req.param("id")))
      })
      app.post(`${route}/history/:id/restore`, async (c) => {
        const f = fields(await body(c), { base: "string?" })
        if (f === null) return invalid()
        const { project, name } = at(c)
        return reply(restoreVersion(ctx, kind, project, name, c.req.param("id"), f.base))
      })
    }
  }

  app.put("/api/projects/:key/changes/:id/files/:name", async (c) => {
    const f = fields(await body(c), { text: "string", base: "string" })
    if (f === null) return invalid()
    return reply(writeChangeFile(ctx, c.req.param("key"), c.req.param("id"), c.req.param("name"), f.text, f.base))
  })

  // The sidebar's settings, `<home>/dashboard.json`: read as empty when missing or invalid, written whole.
  app.get("/api/dashboard", () => json(200, readSettings(ctx)))
  app.put("/api/dashboard", async (c) => {
    const settings = settingsOf(await body(c))
    if (settings === null) return invalid()
    return reply(writeSettings(ctx, settings))
  })

  app.notFound(() => json(404, { error: "not found" }))
  // An error that escaped its route: Hono's own answer for an HTTPException, else one stderr line and a JSON 500.
  app.onError((err, c) => {
    if ("getResponse" in err) return err.getResponse()
    process.stderr.write(`theway: ${c.req.method} ${c.req.path}: ${escaped(err.message)}\n`)
    return json(500, { error: err.message })
  })
  return app
}
